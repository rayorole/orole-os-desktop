//! A service written for the tests: a data folder of its own and the pipe that belongs to it.

use std::{
    fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{self, Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use async_channel::Receiver;
use companion_client::{Client, ClientEvent, Config, Limits, LinkState, endpoint};
use companion_protocol::DaemonEvent;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    task::JoinHandle,
    time::timeout,
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

pub const PATIENCE: Duration = Duration::from_secs(20);

/// A new data folder, removed after the test. The space in its name is there on purpose.
pub struct Home(pub PathBuf);

impl Home {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("companion client {} {}", process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(&dir).unwrap();
        let home = Self(dir);
        home.set_token("first");
        home
    }

    pub fn set_token(&self, token: &str) {
        fs::write(self.0.join("ipc.token"), token).unwrap();
    }

    /// A program that writes down its data folder each time it starts, and then runs `rest`.
    pub fn program(&self, rest: &str) -> PathBuf {
        let path = self.0.join("service.cmd");
        fs::write(&path, format!("@>>\"%~dp0starts.txt\" echo %OROLE_HOME%\r\n{rest}\r\n")).unwrap();
        path
    }

    /// The data folder of every start of [`Home::program`].
    pub fn starts(&self) -> Vec<String> {
        let text = fs::read_to_string(self.0.join("starts.txt")).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    pub async fn wait_for_starts(&self, count: usize) {
        let enough = async {
            while self.starts().len() < count {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        timeout(PATIENCE, enough).await.expect("the service was not started");
    }

    pub fn client(&self, daemon_exe: impl AsRef<Path>) -> (Arc<Client>, Receiver<ClientEvent>) {
        self.client_with(daemon_exe, Limits::default())
    }

    pub fn client_with(
        &self,
        daemon_exe: impl AsRef<Path>,
        limits: Limits,
    ) -> (Arc<Client>, Receiver<ClientEvent>) {
        let config = Config {
            data_dir: self.0.clone(),
            daemon_exe: Some(daemon_exe.as_ref().into()),
            app_version: "9.8.7".into(),
        };
        Client::start_with(config, limits)
    }

    /// A client whose service runs already, so that nothing may be started.
    pub fn client_only(&self) -> (Arc<Client>, Receiver<ClientEvent>) {
        self.client(self.0.join("must-not-be-started.exe"))
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The process of a service that runs already, ended with the test whatever happens.
pub struct OldProcess(Child);

impl OldProcess {
    pub fn start() -> Self {
        let mut command = Command::new("ping");
        command.args(["-n", "60", "127.0.0.1"]).stdout(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
        Self(command.spawn().unwrap())
    }

    pub fn id(&self) -> u32 {
        self.0.id()
    }

    pub fn end(&mut self) {
        let _ = self.0.kill();
        self.0.wait().unwrap();
    }
}

impl Drop for OldProcess {
    fn drop(&mut self) {
        self.end();
    }
}

pub struct Service {
    name: String,
    next: NamedPipeServer,
}

impl Service {
    pub fn listen(home: &Home) -> Self {
        let name = endpoint(&home.0).unwrap();
        let next = ServerOptions::new().first_pipe_instance(true).create(&name).unwrap();
        Self { name, next }
    }

    pub async fn accept(&mut self) -> Connection {
        timeout(PATIENCE, self.next.connect()).await.expect("nobody connected").unwrap();
        let next = ServerOptions::new().create(&self.name).unwrap();
        Connection(BufReader::new(std::mem::replace(&mut self.next, next)))
    }

    /// Accepts every client. The first gets no answer, the next half of one, and so on.
    pub fn stay_silent(mut self) -> JoinHandle<()> {
        tokio::spawn(async move {
            let mut links = Vec::new();
            loop {
                let mut link = self.accept().await;
                if links.len() % 2 == 1 {
                    let _ = link.0.get_mut().write_all(b"{\"id\":1,\"result\":").await;
                }
                links.push(link);
            }
        })
    }

    /// Accepts one client and answers its hello and subscribe.
    pub async fn welcome(&mut self, pid: u32) -> Connection {
        let mut connection = self.accept().await;
        let hello = connection.request().await;
        assert_eq!(hello["method"], "hello");
        connection.answer(&hello, json!({ "version": 1, "daemonVersion": "1.2.3", "pid": pid })).await;
        let subscribe = connection.request().await;
        assert_eq!(subscribe["method"], "subscribe");
        connection.answer(&subscribe, json!({ "ok": true })).await;
        connection
    }
}

pub struct Connection(pub BufReader<NamedPipeServer>);

impl Connection {
    pub async fn request(&mut self) -> Value {
        self.try_request().await.expect("the client closed the link")
    }

    /// `None` when the client closed the link.
    pub async fn try_request(&mut self) -> Option<Value> {
        let mut line = String::new();
        match timeout(PATIENCE, self.0.read_line(&mut line)).await.expect("the client sent nothing") {
            Ok(0) => None,
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => None,
            read => {
                read.unwrap();
                Some(serde_json::from_str(&line).unwrap())
            }
        }
    }

    pub async fn send(&mut self, message: Value) {
        self.send_text(&message.to_string()).await;
    }

    pub async fn send_text(&mut self, line: &str) {
        self.send_bytes(format!("{line}\n").as_bytes()).await;
    }

    pub async fn send_bytes(&mut self, bytes: &[u8]) {
        timeout(PATIENCE, self.0.get_mut().write_all(bytes))
            .await
            .expect("the client does not read")
            .unwrap();
    }

    pub async fn answer(&mut self, request: &Value, result: Value) {
        self.send(json!({ "id": request["id"], "result": result })).await;
    }

    pub async fn refuse(&mut self, request: &Value, code: &str, message: &str) {
        self.send(json!({ "id": request["id"], "error": { "code": code, "message": message } })).await;
    }
}

pub async fn next(events: &Receiver<ClientEvent>) -> ClientEvent {
    timeout(PATIENCE, events.recv()).await.expect("no event came").unwrap()
}

pub async fn next_link(events: &Receiver<ClientEvent>) -> LinkState {
    match next(events).await {
        ClientEvent::Link(state) => state,
        other => panic!("{other:?} instead of a link state"),
    }
}

pub async fn next_daemon(events: &Receiver<ClientEvent>) -> DaemonEvent {
    match next(events).await {
        ClientEvent::Daemon(event) => event,
        other => panic!("{other:?} instead of an event of the daemon"),
    }
}

pub fn ready(pid: u32) -> LinkState {
    LinkState::Ready { version: "1.2.3".into(), pid }
}
