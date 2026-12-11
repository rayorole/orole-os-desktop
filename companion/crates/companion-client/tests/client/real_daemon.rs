//! The client against a real daemon in a data folder of its own:
//! `COMPANION_TEST_DAEMON=<orole-daemon.exe> cargo test -p companion-client real_daemon -- --ignored`

use std::{
    env,
    path::PathBuf,
    time::{Duration, Instant},
};

use crate::service::Home;
use async_channel::Receiver;
use companion_client::{ClientEvent, Daemon, LinkState, call};
use companion_protocol::{
    DaemonEvent, Empty,
    chat::{BotInput, BotsList, BotsSave},
    daemon::{HealthGet, Shutdown},
};
use tokio::time::{sleep, timeout};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
    System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
    },
};

/// A daemon that this test started, ended with the test whatever happens.
struct Started {
    pid: u32,
    handle: HANDLE,
}

impl Started {
    fn new(pid: u32) -> Self {
        // SAFETY: plain call; the handle is closed in `drop`.
        let handle = unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid) };
        assert!(!handle.is_null(), "no process {pid}");
        Self { pid, handle }
    }

    fn kill(&self) {
        // SAFETY: the handle is open.
        unsafe { TerminateProcess(self.handle, 1) };
    }

    fn has_ended(&self, within: Duration) -> bool {
        // SAFETY: the handle is open.
        unsafe { WaitForSingleObject(self.handle, within.as_millis() as u32) == WAIT_OBJECT_0 }
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        self.kill();
        self.has_ended(Duration::from_secs(5));
        // SAFETY: the handle is open and not used again.
        unsafe { CloseHandle(self.handle) };
    }
}

/// The states up to and including the next `Ready`, and its process.
async fn until_ready(events: &Receiver<ClientEvent>) -> (Vec<LinkState>, Started) {
    let mut seen = Vec::new();
    let began = Instant::now();
    loop {
        let event = timeout(Duration::from_secs(40), events.recv()).await.expect("no event came").unwrap();
        let ClientEvent::Link(state) = event else { continue };
        println!("{:>6} ms  {state:?}", began.elapsed().as_millis());
        assert!(!matches!(state, LinkState::Stopped { .. }));
        seen.push(state.clone());
        if let LinkState::Ready { pid, .. } = state {
            return (seen, Started::new(pid));
        }
    }
}

#[tokio::test]
#[ignore = "needs COMPANION_TEST_DAEMON, the path of a built orole-daemon.exe"]
async fn real_daemon() {
    let exe = PathBuf::from(env::var_os("COMPANION_TEST_DAEMON").expect("COMPANION_TEST_DAEMON is not set"));
    let home = Home::new();
    let (client, events) = home.client(&exe);
    let (seen, first) = until_ready(&events).await;
    assert_eq!(seen[0], LinkState::Connecting);
    let health = call::<HealthGet>(&*client, Empty {}).await.unwrap();
    assert_eq!(health.pid, first.pid);
    assert_eq!(client.link(), LinkState::Ready { version: health.version, pid: first.pid });

    assert_eq!(call::<BotsList>(&*client, Empty {}).await.unwrap(), []);
    let input = BotInput { name: "Zoë 😀".into(), ..Default::default() };
    let bot = call::<BotsSave>(&*client, input).await.unwrap();
    let told = async {
        loop {
            if let ClientEvent::Daemon(DaemonEvent::ChatBot(change)) = events.recv().await.unwrap() {
                break change.id;
            }
        }
    };
    assert_eq!(timeout(Duration::from_secs(10), told).await.expect("no event for the new bot"), bot.id);
    assert_eq!(call::<BotsList>(&*client, Empty {}).await.unwrap(), std::slice::from_ref(&bot));

    println!("killing {}", first.pid);
    first.kill();
    let (seen, second) = until_ready(&events).await;
    assert_eq!(seen[..2], [LinkState::Connecting, LinkState::Restarting { attempt: 2 }]);
    assert_ne!(second.pid, first.pid);
    assert_eq!(call::<BotsList>(&*client, Empty {}).await.unwrap()[0].name, bot.name);

    println!("asking for a restart");
    client.restart();
    let (seen, third) = until_ready(&events).await;
    assert_eq!(seen[0], LinkState::Restarting { attempt: 1 });
    assert!(second.has_ended(Duration::ZERO), "two daemons at the same time");
    assert_eq!(call::<BotsList>(&*client, Empty {}).await.unwrap()[0].name, bot.name);

    // Without a client nobody starts it again.
    call::<Shutdown>(&*client, Empty {}).await.unwrap();
    drop(client);
    assert!(third.has_ended(Duration::from_secs(20)), "the daemon did not stop");
    sleep(Duration::from_millis(200)).await;
    assert!(!home.0.join("ipc.token").exists());
    println!("{} has ended", third.pid);
}
