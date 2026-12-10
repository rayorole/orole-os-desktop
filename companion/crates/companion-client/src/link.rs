//! The one connection to the daemon, kept by a thread of its own.

use std::{
    collections::{BTreeSet, HashMap},
    env, fs, io,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use async_channel::{Receiver, Sender};
use companion_protocol::{
    DaemonEvent, Empty, Incoming, MAX_FRAME, Method, RpcError,
    daemon::{
        CancelParams, CancelRequest, Hello, HelloParams, HelloResult, Shutdown, Subscribe, SubscribeParams,
    },
    decode, encode,
};
use futures::{FutureExt, future::BoxFuture};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf},
    net::windows::named_pipe::{ClientOptions, NamedPipeClient},
    runtime, select,
    sync::{mpsc, oneshot},
    task::JoinSet,
    time::{Instant, sleep, sleep_until, timeout},
};
use windows_sys::Win32::Storage::FileSystem::SECURITY_ANONYMOUS;

use crate::{
    ClientEvent, DISCONNECTED, Daemon, LinkState, NOT_SENT,
    endpoint::{endpoint, full_path},
    launch::Process,
    limits::Limits,
};

/// The daemon writes its token after it opens the pipe, so the token we read may be that of the last one.
const TOKEN_GRACE: Duration = Duration::from_secs(5);
const PAUSE: Duration = Duration::from_millis(50);
/// When links are lost faster than this, there is a pause this long between them.
const BETWEEN_LINKS: Duration = Duration::from_secs(1);
/// Adding a very long time to a moment panics.
const LONGEST_CALL: Duration = Duration::from_secs(365 * 24 * 60 * 60);

const MAX_STARTS: usize = 3;
const START_WINDOW: Duration = Duration::from_secs(60);
const BETWEEN_STARTS: Duration = Duration::from_secs(1);

pub struct Config {
    pub data_dir: PathBuf,
    /// The program to start when no daemon runs. `None` is `orole-daemon.exe` beside this app.
    pub daemon_exe: Option<PathBuf>,
    pub app_version: String,
}

/// Keeps the app connected. Dropping it closes the link; the daemon goes on.
pub struct Client {
    shared: Arc<Shared>,
    restarts: mpsc::UnboundedSender<()>,
    _alive: oneshot::Sender<()>,
}

type Answer = Result<Value, RpcError>;

struct Shared {
    link: Mutex<Link>,
    last_id: AtomicU64,
}

struct Link {
    state: LinkState,
    /// Present while the state is `Ready`.
    requests: Option<mpsc::UnboundedSender<Request>>,
}

enum Request {
    Call { id: u64, method: &'static str, params: Value, timeout: Duration, reply: oneshot::Sender<Answer> },
    Cancel { id: u64 },
}

impl Shared {
    fn next_id(&self) -> u64 {
        self.last_id.fetch_add(1, Ordering::Relaxed) + 1
    }
}

impl Client {
    /// Connects in the background, and starts the daemon if there is none. The receiver has no limit:
    /// the daemon hangs up on an app that does not keep up, so its messages wait here instead.
    pub fn start(config: Config) -> (Arc<Self>, Receiver<ClientEvent>) {
        Self::start_with(config, Limits::default())
    }

    pub fn start_with(config: Config, limits: Limits) -> (Arc<Self>, Receiver<ClientEvent>) {
        let link = Link { state: LinkState::Connecting, requests: None };
        let shared = Arc::new(Shared { link: Mutex::new(link), last_id: AtomicU64::new(0) });
        let (events, receiver) = async_channel::unbounded();
        let (restarts, restart_requests) = mpsc::unbounded_channel();
        let (alive, dropped) = oneshot::channel();
        let keeper = Keeper {
            config,
            limits,
            shared: shared.clone(),
            events,
            restarts: restart_requests,
            process: None,
            starts: Vec::new(),
            start_error: None,
            was_ready: false,
            stopping: false,
        };
        let runtime = runtime::Builder::new_current_thread().enable_all().build();
        let runtime = runtime.expect("Windows gives a completion port");
        let work = async move {
            select! {
                () = keeper.run() => {}
                _ = dropped => {}
            }
        };
        thread::Builder::new()
            .name("companion-client".into())
            .spawn(move || runtime.block_on(work))
            .expect("Windows gives a thread");
        (Arc::new(Self { shared, restarts, _alive: alive }), receiver)
    }
}

impl Daemon for Client {
    fn call_raw(&self, method: &'static str, params: Value, timeout: Duration) -> BoxFuture<'static, Answer> {
        let shared = self.shared.clone();
        async move {
            let Some(requests) = shared.link.lock().unwrap().requests.clone() else {
                return Err(not_sent());
            };
            let id = shared.next_id();
            let (reply, answer) = oneshot::channel();
            if requests.send(Request::Call { id, method, params, timeout, reply }).is_err() {
                return Err(not_sent());
            }
            let _cancel = CancelOnDrop { id, requests };
            answer.await.unwrap_or_else(|_| Err(disconnected()))
        }
        .boxed()
    }

    fn restart(&self) {
        let _ = self.restarts.send(());
    }

    fn link(&self) -> LinkState {
        self.shared.link.lock().unwrap().state.clone()
    }
}

/// After an answer there is nothing left to cancel, and the request is ignored.
struct CancelOnDrop {
    id: u64,
    requests: mpsc::UnboundedSender<Request>,
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        let _ = self.requests.send(Request::Cancel { id: self.id });
    }
}

fn not_sent() -> RpcError {
    RpcError::new(NOT_SENT, "The service is not connected. Nothing was sent.")
}

fn disconnected() -> RpcError {
    RpcError::new(DISCONNECTED, "The connection was lost before the answer came. The request may have run.")
}

/// Why there is no connection yet.
enum Failure {
    /// Nobody listens.
    Missing,
    /// Somebody listens but does not answer.
    Silent,
    Refused(RpcError),
}

struct Keeper {
    config: Config,
    limits: Limits,
    shared: Arc<Shared>,
    events: Sender<ClientEvent>,
    restarts: mpsc::UnboundedReceiver<()>,
    /// The last daemon we knew. While it runs, no other is started: two would share one database.
    process: Option<Process>,
    starts: Vec<Instant>,
    start_error: Option<io::Error>,
    was_ready: bool,
    /// `process` hung up because we asked it to stop.
    stopping: bool,
}

impl Keeper {
    async fn run(mut self) {
        self.publish(ClientEvent::Link(LinkState::Connecting));
        let mut lost: Option<Instant> = None;
        loop {
            match self.connect().await {
                Ok(connection) => {
                    self.serve(connection).await;
                    // Every `Ready` makes the app fetch its screen again.
                    if lost.is_some_and(|at| at.elapsed() < BETWEEN_LINKS) {
                        sleep(BETWEEN_LINKS).await;
                    }
                    lost = Some(Instant::now());
                }
                Err(reason) => {
                    self.forget_restarts();
                    self.set(LinkState::Stopped { reason }, None);
                    if self.restarts.recv().await.is_none() {
                        return;
                    }
                    self.starts.clear();
                    self.set(LinkState::Connecting, None);
                }
            }
        }
    }

    /// Pressing twice, or while a start is going on, must not cause another one later.
    fn forget_restarts(&mut self) {
        while self.restarts.try_recv().is_ok() {}
    }

    fn publish(&self, event: ClientEvent) {
        let _ = self.events.try_send(event);
    }

    fn set(&self, state: LinkState, requests: Option<mpsc::UnboundedSender<Request>>) {
        let link = Link { state: state.clone(), requests };
        let old = std::mem::replace(&mut *self.shared.link.lock().unwrap(), link);
        if old.state != state {
            self.publish(ClientEvent::Link(state));
        }
    }

    /// Dials until the daemon answers, and starts it when there is none. Gives up with a reason for people.
    async fn connect(&mut self) -> Result<Connection, String> {
        let endpoint = endpoint(&self.config.data_dir)
            .map_err(|error| format!("The data folder cannot be used: {error}"))?;
        let mut since = Instant::now();
        let mut refused_since = None;
        loop {
            let dialled = self.dial(&endpoint).await;
            let running = self.process.as_ref().is_some_and(Process::is_running);
            if self.stopping && !running {
                self.stopping = false;
                since = Instant::now();
            }
            match dialled {
                Ok(connection) => return Ok(connection),
                Err(Failure::Refused(error)) if error.is("unauthenticated") => {
                    if refused_since.get_or_insert_with(Instant::now).elapsed() > TOKEN_GRACE {
                        return Err("The service that is running does not accept this app.".into());
                    }
                }
                Err(Failure::Refused(error)) => {
                    return Err(format!("The service that is running does not work with this app: {error}"));
                }
                Err(Failure::Missing) if !running => {
                    if self.starts.last().is_none_or(|last| last.elapsed() > BETWEEN_STARTS) {
                        self.start()?;
                        since = Instant::now();
                    }
                }
                Err(Failure::Missing | Failure::Silent) if self.stopping => {
                    if since.elapsed() > self.limits.stop {
                        return Err("The old service is still stopping.".into());
                    }
                }
                Err(Failure::Missing | Failure::Silent) => {
                    if since.elapsed() > self.limits.answer {
                        return Err("The service is running but does not answer.".into());
                    }
                }
            }
            sleep(PAUSE).await;
        }
    }

    /// Fails only when the daemon was started too often.
    fn start(&mut self) -> Result<(), String> {
        self.starts.retain(|at| at.elapsed() < START_WINDOW);
        if self.starts.len() == MAX_STARTS {
            return Err(match &self.start_error {
                Some(error) => format!("The service could not be started: {error}"),
                None => format!("The service stopped {MAX_STARTS} times within a minute."),
            });
        }
        self.starts.push(Instant::now());
        if self.was_ready || self.starts.len() > 1 {
            self.set(LinkState::Restarting { attempt: self.starts.len() as u8 }, None);
        }
        match self.launch() {
            Ok(process) => (self.process, self.start_error) = (Some(process), None),
            Err(error) => self.start_error = Some(error),
        }
        Ok(())
    }

    fn launch(&self) -> io::Result<Process> {
        let exe = match &self.config.daemon_exe {
            Some(exe) => exe.clone(),
            None => env::current_exe()?.with_file_name("orole-daemon.exe"),
        };
        Process::start(&exe, &full_path(&self.config.data_dir)?)
            .map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", exe.display())))
    }

    async fn dial(&self, endpoint: &str) -> Result<Connection, Failure> {
        // Anonymous: whoever listens there cannot act as the user.
        let pipe = ClientOptions::new().security_qos_flags(SECURITY_ANONYMOUS).open(endpoint);
        let pipe = pipe.map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => Failure::Missing,
            _ => Failure::Silent,
        })?;
        timeout(self.limits.sign_on, self.sign_on(pipe)).await.unwrap_or(Err(Failure::Silent))
    }

    async fn sign_on(&self, pipe: NamedPipeClient) -> Result<Connection, Failure> {
        let (reader, writer) = tokio::io::split(pipe);
        let reader = BufReader::with_capacity(64 << 10, reader);
        let mut connection = Connection { reader, writer, hello: HelloResult::default(), early: Vec::new() };
        // Every daemon has a new token. Without the file the daemon refuses us, and we try again.
        let token = fs::read_to_string(self.config.data_dir.join("ipc.token")).unwrap_or_default();
        let hello = HelloParams::new(token, format!("companion/{}", self.config.app_version));
        connection.hello = connection.ask::<Hello>(self.shared.next_id(), hello).await?;
        let topics = SubscribeParams { topics: vec!["*".into()] };
        connection.ask::<Subscribe>(self.shared.next_id(), topics).await?;
        Ok(connection)
    }

    /// Carries calls and events until the link is gone.
    async fn serve(&mut self, connection: Connection) {
        let Connection { reader, writer, hello, early } = connection;
        self.process = Process::open(hello.pid);
        self.was_ready = true;
        self.stopping = false;
        self.forget_restarts();

        let (sender, mut requests) = mpsc::unbounded_channel();
        self.set(LinkState::Ready { version: hello.daemon_version, pid: hello.pid }, Some(sender));
        early.into_iter().for_each(|event| self.publish(event));

        let (replies, mut answered) = mpsc::unbounded_channel();
        let (lines, queued) = mpsc::unbounded_channel();
        let mut tasks = JoinSet::new();
        tasks.spawn(read(reader, self.events.clone(), replies));
        tasks.spawn(write(writer, queued));
        let mut calls =
            Calls { shared: self.shared.clone(), lines, open: HashMap::new(), due: BTreeSet::new() };
        let mut closing = None;
        loop {
            let due = calls.due.first().map(|(at, _)| *at);
            select! {
                reply = answered.recv() => match reply {
                    Some((id, answer)) => calls.finish(id, answer),
                    None => {
                        self.stopping = closing.is_some();
                        break;
                    }
                },
                Some(request) = requests.recv() => calls.accept(request),
                () = until(due) => calls.expire(),
                Some(()) = self.restarts.recv(), if closing.is_none() => {
                    self.starts.clear();
                    self.set(LinkState::Restarting { attempt: 1 }, None);
                    calls.send::<Shutdown>(Empty {});
                    closing = Some(Instant::now() + self.limits.answer);
                }
                // A daemon that does not stop stays in use.
                () = until(closing) => break,
            }
        }
        if closing.is_none() {
            self.set(LinkState::Connecting, None);
        }
        requests.close();
        while let Ok(request) = requests.try_recv() {
            if let Request::Call { reply, .. } = request {
                let _ = reply.send(Err(not_sent()));
            }
        }
    }
}

/// Never, when there is no such moment.
async fn until(moment: Option<Instant>) {
    match moment {
        Some(moment) => sleep_until(moment).await,
        None => std::future::pending().await,
    }
}

/// The calls that wait for an answer. Dropping them tells their callers that the link is gone.
struct Calls {
    shared: Arc<Shared>,
    lines: mpsc::UnboundedSender<Vec<u8>>,
    open: HashMap<u64, (Instant, oneshot::Sender<Answer>)>,
    /// The same calls, the first to time out first.
    due: BTreeSet<(Instant, u64)>,
}

impl Calls {
    fn accept(&mut self, request: Request) {
        match request {
            Request::Call { id, method, params, timeout, reply } => {
                let line = encode(id, method, &params);
                // The daemon hangs up on a longer line.
                if line.len() - 1 > MAX_FRAME {
                    let _ = reply.send(Err(RpcError::new("too_large", "This is too large to send.")));
                    return;
                }
                let at = Instant::now() + timeout.min(LONGEST_CALL);
                self.open.insert(id, (at, reply));
                self.due.insert((at, id));
                let _ = self.lines.send(line);
            }
            Request::Cancel { id } => {
                if self.remove(id).is_some() {
                    self.send::<CancelRequest>(CancelParams { id });
                }
            }
        }
    }

    fn finish(&mut self, id: u64, answer: Answer) {
        if let Some(reply) = self.remove(id) {
            let _ = reply.send(answer);
        }
    }

    fn expire(&mut self) {
        while let Some(&(at, id)) = self.due.first()
            && at <= Instant::now()
        {
            self.finish(id, Err(RpcError::new("timeout", "The service did not answer in time.")));
            self.send::<CancelRequest>(CancelParams { id });
        }
    }

    fn remove(&mut self, id: u64) -> Option<oneshot::Sender<Answer>> {
        let (at, reply) = self.open.remove(&id)?;
        self.due.remove(&(at, id));
        Some(reply)
    }

    /// Sends a request whose answer nobody needs.
    fn send<M: Method>(&self, params: M::Params) {
        let _ = self.lines.send(encode(self.shared.next_id(), M::NAME, &params));
    }
}

type Reader = BufReader<ReadHalf<NamedPipeClient>>;

struct Connection {
    reader: Reader,
    writer: WriteHalf<NamedPipeClient>,
    hello: HelloResult,
    /// Events that came before the answer to `subscribe`.
    early: Vec<ClientEvent>,
}

impl Connection {
    /// One request and its answer, before the link carries anything else.
    async fn ask<M: Method>(&mut self, id: u64, params: M::Params) -> Result<M::Result, Failure> {
        self.writer.write_all(&encode(id, M::NAME, &params)).await.map_err(|_| Failure::Silent)?;
        let mut line = Vec::new();
        while read_line(&mut self.reader, &mut line).await {
            match understand(&line) {
                Some(Incoming::Reply { id: answered, result }) if answered == id => {
                    let result = M::decode(result.map_err(Failure::Refused)?);
                    let unreadable = |_| RpcError::new("bad_reply", "The answer could not be read.");
                    return result.map_err(unreadable).map_err(Failure::Refused);
                }
                Some(Incoming::Event { topic, data }) => self.early.extend(event(&topic, data)),
                _ => {}
            }
        }
        Err(Failure::Silent)
    }
}

/// False when the link is gone, or useless because a line has no end.
async fn read_line(reader: &mut Reader, line: &mut Vec<u8>) -> bool {
    line.clear();
    let read = reader.take(MAX_FRAME as u64 + 1).read_until(b'\n', line).await;
    read.is_ok() && line.ends_with(b"\n")
}

/// An answer that cannot be read is an error for its caller, who would wait for nothing otherwise.
fn understand(line: &[u8]) -> Option<Incoming> {
    decode(line).ok().or_else(|| {
        let error = RpcError::new("bad_reply", "The service answered, but the answer could not be read.");
        Some(Incoming::Reply { id: answered_id(line)?, result: Err(error) })
    })
}

/// Go writes the id first, so it can be read whatever follows. Events have none.
fn answered_id(line: &[u8]) -> Option<u64> {
    let rest = line.strip_prefix(b"{\"id\":")?;
    let end = rest.iter().position(|byte| *byte == b',')?;
    std::str::from_utf8(&rest[..end]).ok()?.parse().ok()
}

fn event(topic: &str, data: Value) -> Option<ClientEvent> {
    match DaemonEvent::parse(topic, data) {
        Ok(DaemonEvent::Unknown { .. }) => None,
        Ok(event) => Some(ClientEvent::Daemon(event)),
        Err(_) => Some(ClientEvent::Daemon(DaemonEvent::Unknown { topic: topic.into() })),
    }
}

async fn read(
    mut reader: Reader,
    events: Sender<ClientEvent>,
    replies: mpsc::UnboundedSender<(u64, Answer)>,
) {
    let mut line = Vec::new();
    while read_line(&mut reader, &mut line).await {
        match understand(&line) {
            Some(Incoming::Reply { id, result }) => drop(replies.send((id, result))),
            Some(Incoming::Event { topic, data }) => {
                if let Some(event) = event(&topic, data) {
                    let _ = events.try_send(event);
                }
            }
            // One message that cannot be read is no reason to lose the link.
            None => {}
        }
    }
}

/// Stops when the link is gone; it is the reader that reports it.
async fn write(mut writer: WriteHalf<NamedPipeClient>, mut lines: mpsc::UnboundedReceiver<Vec<u8>>) {
    while let Some(line) = lines.recv().await {
        if writer.write_all(&line).await.is_err() {
            return;
        }
    }
}
