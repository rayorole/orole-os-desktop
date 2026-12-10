//! The client against a pipe served by the test.

use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use crate::service::{Home, PATIENCE, Service, next_daemon, next_link, ready};
use companion_client::{Client, DISCONNECTED, Daemon, LinkState, NOT_SENT, call};
use companion_protocol::{DaemonEvent, Empty, Id, MAX_FRAME, RpcError, agents, chat, daemon::HealthGet};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

const LONG: Duration = Duration::from_secs(60);

fn ask(client: &Client, method: &'static str) -> tokio::task::JoinHandle<Result<Value, RpcError>> {
    tokio::spawn(client.call_raw(method, json!({}), LONG))
}

#[tokio::test]
async fn sends_hello_then_subscribe_then_ready() {
    let home = Home::new();
    let mut service = Service::listen(&home);
    let (client, events) = home.client_only();
    let mut link = service.accept().await;

    let hello = link.request().await;
    assert_eq!(hello["method"], "hello");
    assert_eq!(
        hello["params"],
        json!({ "minVersion": 1, "version": 1, "token": "first", "client": "companion/9.8.7" })
    );
    link.answer(&hello, json!({ "version": 1, "daemonVersion": "1.2.3", "pid": 0 })).await;

    let subscribe = link.request().await;
    assert_eq!(subscribe["method"], "subscribe");
    assert_eq!(subscribe["params"], json!({ "topics": ["*"] }));
    assert_eq!(client.link(), LinkState::Connecting);
    // The daemon can publish before its answer is on the way.
    link.send(json!({ "event": "agents.removed", "data": { "id": "early" } })).await;
    link.answer(&subscribe, json!({ "ok": true })).await;

    assert_eq!(next_link(&events).await, LinkState::Connecting);
    assert_eq!(next_link(&events).await, ready(0));
    assert_eq!(client.link(), ready(0));
    assert_eq!(next_daemon(&events).await, DaemonEvent::AgentRemoved(Id::new("early")));
}

#[tokio::test]
async fn replies_out_of_order_reach_their_callers() {
    let home = Home::new();
    let mut service = Service::listen(&home);
    let (client, events) = home.client_only();
    let mut link = service.welcome(0).await;
    assert_eq!(next_link(&events).await, LinkState::Connecting);
    assert_eq!(next_link(&events).await, ready(0));

    let first = ask(&client, "first");
    let first_request = link.request().await;
    let second = ask(&client, "second");
    let second_request = link.request().await;
    let third = ask(&client, "third");
    let third_request = link.request().await;
    link.answer(&third_request, json!("3")).await;
    link.refuse(&first_request, "not_found", "No such thing.").await;
    link.answer(&second_request, Value::Null).await;

    assert_eq!(first.await.unwrap(), Err(RpcError::new("not_found", "No such thing.")));
    assert_eq!(second.await.unwrap(), Ok(Value::Null));
    assert_eq!(third.await.unwrap(), Ok(json!("3")));
}

#[tokio::test]
async fn typed_calls_work_without_tokio() {
    let home = Home::new();
    let mut service = Service::listen(&home);
    let (client, events) = home.client_only();
    let mut link = service.welcome(0).await;
    next_link(&events).await;
    next_link(&events).await;

    let caller = std::thread::spawn(move || {
        futures::executor::block_on(async {
            let bots = call::<chat::BotsList>(&*client, Empty {}).await;
            let health = call::<HealthGet>(&*client, Empty {}).await;
            (bots, health.unwrap_err().code)
        })
    });
    let request = link.request().await;
    assert_eq!((&request["method"], &request["params"]), (&json!("chat.bots.list"), &json!({})));
    link.answer(&request, Value::Null).await;
    let request = link.request().await;
    link.answer(&request, json!("no health")).await;
    assert_eq!(caller.join().unwrap(), (Ok(vec![]), "bad_reply".into()));
}

#[tokio::test]
async fn lost_link_fails_open_calls_and_never_resends() {
    let home = Home::new();
    let mut service = Service::listen(&home);
    let (client, events) = home.client_only();
    let mut link = service.welcome(0).await;
    next_link(&events).await;
    next_link(&events).await;

    let answered = ask(&client, "answered");
    let request = link.request().await;
    let open = ask(&client, "chat.send");
    link.request().await;
    // An answer that was sent just before the link went still counts.
    link.answer(&request, json!(1)).await;
    drop(link);
    assert_eq!(answered.await.unwrap(), Ok(json!(1)));
    assert!(open.await.unwrap().unwrap_err().is(DISCONNECTED));
    assert_eq!(next_link(&events).await, LinkState::Connecting);

    let mut link = service.accept().await;
    let hello = link.request().await;
    let refused = client.call_raw("chat.send", json!({}), LONG).await;
    assert!(refused.unwrap_err().is(NOT_SENT));
    link.answer(&hello, json!({ "version": 1, "daemonVersion": "1.2.3", "pid": 0 })).await;
    let subscribe = link.request().await;
    link.answer(&subscribe, json!({})).await;
    assert_eq!(next_link(&events).await, ready(0));

    let _later = ask(&client, "later");
    assert_eq!(link.request().await["method"], "later");
}

#[tokio::test]
async fn rereads_token_on_every_dial() {
    let home = Home::new();
    let mut service = Service::listen(&home);
    let (client, events) = home.client_only();

    let mut link = service.accept().await;
    let hello = link.request().await;
    assert_eq!(hello["params"]["token"], "first");
    home.set_token("second");
    link.refuse(&hello, "unauthenticated", "invalid token").await;

    let mut link = service.accept().await;
    let hello = link.request().await;
    assert_eq!(hello["params"]["token"], "second");
    link.answer(&hello, json!({ "version": 1, "daemonVersion": "1.2.3", "pid": 0 })).await;
    let subscribe = link.request().await;
    link.answer(&subscribe, json!({})).await;
    assert_eq!(next_link(&events).await, LinkState::Connecting);
    assert_eq!(next_link(&events).await, ready(0));

    home.set_token("third");
    drop(link);
    assert_eq!(service.accept().await.request().await["params"]["token"], "third");
    assert!(!format!("{:?}", client.link()).contains("second"));
}

#[tokio::test]
async fn wrong_token_stops_after_five_seconds_without_a_second_daemon() {
    let home = Home::new();
    let mut service = Service::listen(&home);
    let (_client, events) = home.client(home.program(""));
    assert_eq!(next_link(&events).await, LinkState::Connecting);
    let began = Instant::now();
    let refusing = tokio::spawn(async move {
        loop {
            let mut link = service.accept().await;
            let hello = link.request().await;
            link.refuse(&hello, "unauthenticated", "invalid token").await;
        }
    });
    assert!(matches!(next_link(&events).await, LinkState::Stopped { .. }));
    assert!(began.elapsed() > Duration::from_millis(4500), "gave up after {:?}", began.elapsed());
    assert_eq!(home.starts(), [""; 0]);
    refusing.abort();
}

#[tokio::test]
async fn starts_the_daemon_when_none_runs() {
    let home = Home::new();
    let (_client, events) = home.client(home.program("@ping -n 4 127.0.0.1 >nul"));
    home.wait_for_starts(1).await;
    let mut service = Service::listen(&home);
    let link = service.welcome(0).await;
    assert_eq!(next_link(&events).await, LinkState::Connecting);
    assert_eq!(next_link(&events).await, ready(0));
    assert_eq!(home.starts(), [home.0.to_str().unwrap()]);

    drop((service, link));
    assert_eq!(next_link(&events).await, LinkState::Connecting);
    assert_eq!(next_link(&events).await, LinkState::Restarting { attempt: 2 });
    home.wait_for_starts(2).await;
    let mut service = Service::listen(&home);
    let _link = service.welcome(0).await;
    assert_eq!(next_link(&events).await, ready(0));
    assert_eq!(home.starts().len(), 2);
}

#[tokio::test]
async fn three_failed_starts_then_stopped() {
    let home = Home::new();
    let (client, events) = home.client(home.program("@exit 1"));
    assert_eq!(next_link(&events).await, LinkState::Connecting);
    assert_eq!(next_link(&events).await, LinkState::Restarting { attempt: 2 });
    assert_eq!(next_link(&events).await, LinkState::Restarting { attempt: 3 });
    let stopped = next_link(&events).await;
    assert!(matches!(stopped, LinkState::Stopped { .. }), "{stopped:?}");
    assert_eq!(client.link(), stopped);
    sleep(Duration::from_millis(1500)).await;
    assert_eq!(home.starts().len(), 3);
    assert!(client.call_raw("x", json!({}), LONG).await.unwrap_err().is(NOT_SENT));

    // Pressed twice, it still means one more round.
    client.restart();
    client.restart();
    assert_eq!(next_link(&events).await, LinkState::Connecting);
    while next_link(&events).await != stopped {}
    sleep(Duration::from_millis(500)).await;
    assert_eq!((client.link(), home.starts().len()), (stopped, 6));

    home.program("@ping -n 4 127.0.0.1 >nul");
    client.restart();
    home.wait_for_starts(7).await;
    let mut service = Service::listen(&home);
    let _link = service.welcome(0).await;
    while next_link(&events).await != ready(0) {}
}

#[tokio::test]
async fn a_missing_program_is_named() {
    let home = Home::new();
    let (_client, events) = home.client_only();
    let reason = loop {
        if let LinkState::Stopped { reason } = next_link(&events).await {
            break reason;
        }
    };
    assert!(reason.contains("must-not-be-started.exe"), "{reason}");
}

#[tokio::test]
async fn restart_waits_until_the_old_process_has_ended() {
    let home = Home::new();
    let mut old = Command::new("ping").args(["-n", "60", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
    let mut service = Service::listen(&home);
    let (client, events) = home.client(home.program("@ping -n 4 127.0.0.1 >nul"));
    let mut link = service.welcome(old.id()).await;
    assert_eq!(next_link(&events).await, LinkState::Connecting);
    assert_eq!(next_link(&events).await, ready(old.id()));

    let open = ask(&client, "agents.start");
    link.request().await;
    client.restart();
    client.restart();
    let shutdown = link.request().await;
    assert_eq!(shutdown["method"], "daemon.shutdown");
    assert_eq!(next_link(&events).await, LinkState::Restarting { attempt: 1 });
    assert!(client.call_raw("x", json!({}), LONG).await.unwrap_err().is(NOT_SENT));
    link.answer(&shutdown, json!({})).await;
    drop((service, link));
    assert!(open.await.unwrap().unwrap_err().is(DISCONNECTED));

    sleep(Duration::from_secs(1)).await;
    let early = home.starts();
    old.kill().unwrap();
    old.wait().unwrap();
    assert_eq!(early, [""; 0], "started beside the old process");

    home.wait_for_starts(1).await;
    let mut service = Service::listen(&home);
    let mut link = service.welcome(0).await;
    assert_eq!(next_link(&events).await, ready(0));
    let _later = ask(&client, "later");
    assert_eq!(link.request().await["method"], "later", "pressing twice restarts once");
}

#[tokio::test]
async fn slow_consumer_does_not_block_the_pipe() {
    let home = Home::new();
    let mut service = Service::listen(&home);
    let (client, events) = home.client_only();
    let mut link = service.welcome(0).await;
    for n in 0..10_000 {
        link.send(json!({ "event": "agents.removed", "data": { "id": n.to_string() } })).await;
    }
    let call = ask(&client, "still.there");
    let request = link.request().await;
    link.answer(&request, json!(true)).await;
    assert_eq!(call.await.unwrap(), Ok(json!(true)));

    next_link(&events).await;
    next_link(&events).await;
    for n in 0..10_000 {
        assert_eq!(next_daemon(&events).await, DaemonEvent::AgentRemoved(Id::new(n.to_string())));
    }
}

#[tokio::test]
async fn a_client_that_is_sending_still_reads() {
    let home = Home::new();
    let mut service = Service::listen(&home);
    let (client, events) = home.client_only();
    let mut link = service.welcome(0).await;
    next_link(&events).await;
    next_link(&events).await;

    // Far more than the pipe holds, so the client is stuck in the middle of this message.
    let text = "x".repeat(MAX_FRAME / 2);
    let sending = tokio::spawn(client.call_raw("big", json!({ "text": text }), LONG));
    sleep(Duration::from_millis(100)).await;
    for n in 0..1000 {
        link.send(json!({ "event": "agents.removed", "data": { "id": n.to_string() } })).await;
    }
    let request = link.request().await;
    assert_eq!(request["params"]["text"], text);
    link.answer(&request, json!(1)).await;
    assert_eq!(sending.await.unwrap(), Ok(json!(1)));
}

#[tokio::test]
async fn dropping_a_call_sends_cancel() {
    let home = Home::new();
    let mut service = Service::listen(&home);
    let (client, events) = home.client_only();
    let mut link = service.welcome(0).await;
    next_link(&events).await;
    next_link(&events).await;

    drop(client.call_raw("never.polled", json!({}), LONG));
    let call = ask(&client, "dropped");
    let request = link.request().await;
    assert_eq!(request["method"], "dropped");
    call.abort();
    let cancel = link.request().await;
    assert_eq!((&cancel["method"], &cancel["params"]), (&json!("cancel"), &json!({ "id": request["id"] })));
    assert_ne!(cancel["id"], request["id"]);
    link.answer(&cancel, json!({ "ok": true })).await;
    link.refuse(&request, "canceled", "canceled").await;

    // A call that was answered needs no cancel.
    let call = ask(&client, "answered");
    let request = link.request().await;
    link.answer(&request, json!(1)).await;
    assert_eq!(call.await.unwrap(), Ok(json!(1)));
    let _later = ask(&client, "later");
    assert_eq!(link.request().await["method"], "later");
}

#[tokio::test]
async fn late_answer_is_a_timeout_and_is_canceled() {
    let home = Home::new();
    let mut service = Service::listen(&home);
    let (client, events) = home.client_only();
    let mut link = service.welcome(0).await;
    next_link(&events).await;
    next_link(&events).await;

    let patient = ask(&client, "patient");
    let patient_request = link.request().await;
    let hasty = tokio::spawn(client.call_raw("hasty", json!({}), Duration::from_millis(200)));
    let hasty_request = link.request().await;
    assert!(hasty.await.unwrap().unwrap_err().is("timeout"));
    let cancel = link.request().await;
    assert_eq!((&cancel["method"], &cancel["params"]["id"]), (&json!("cancel"), &hasty_request["id"]));
    link.answer(&hasty_request, json!("late")).await;
    link.answer(&patient_request, json!("in time")).await;
    assert_eq!(patient.await.unwrap(), Ok(json!("in time")));
}

#[tokio::test]
async fn too_large_request_is_not_sent() {
    let home = Home::new();
    let mut service = Service::listen(&home);
    let (client, events) = home.client_only();
    let mut link = service.welcome(0).await;
    next_link(&events).await;
    next_link(&events).await;

    // The daemon hangs up on a longer line, and every other call would be lost with it.
    let large = client.call_raw("large", json!("x".repeat(MAX_FRAME)), LONG).await;
    assert!(large.unwrap_err().is("too_large"));
    let _later = ask(&client, "later");
    assert_eq!(link.request().await["method"], "later");
}

#[tokio::test]
async fn unreadable_messages_do_not_end_the_link() {
    let home = Home::new();
    let mut service = Service::listen(&home);
    let (_client, events) = home.client_only();
    let mut link = service.welcome(0).await;
    next_link(&events).await;
    next_link(&events).await;

    link.send_text("{ not json").await;
    link.send(json!({ "event": "terminal.output", "data": { "id": "t" } })).await;
    link.send(json!({ "event": "agents.updated", "data": "no session" })).await;
    link.send(json!({ "event": "agents.removed", "data": { "id": "a" } })).await;
    assert_eq!(next_daemon(&events).await, DaemonEvent::Unknown { topic: "agents.updated".into() });
    assert_eq!(next_daemon(&events).await, DaemonEvent::AgentRemoved(Id::new("a")));
}

#[tokio::test]
async fn endless_line_ends_the_link() {
    let home = Home::new();
    let mut service = Service::listen(&home);
    let (_client, events) = home.client_only();
    let mut link = service.welcome(0).await;
    next_link(&events).await;
    next_link(&events).await;
    // A message of the largest size still arrives.
    let frame = |id: &str| json!({ "event": "agents.removed", "data": { "id": id } }).to_string();
    let id = "x".repeat(MAX_FRAME - frame("").len());
    link.send_text(&frame(&id)).await;
    assert_eq!(next_daemon(&events).await, DaemonEvent::AgentRemoved(Id::new(id)));

    let sending = tokio::spawn(async move { link.send_text(&"x".repeat(MAX_FRAME + 100)).await });
    assert_eq!(next_link(&events).await, LinkState::Connecting);
    let _ = sending.await;
}

#[tokio::test]
async fn dropping_the_client_closes_the_link() {
    let home = Home::new();
    let mut service = Service::listen(&home);
    let (client, events) = home.client_only();
    let mut link = service.welcome(0).await;
    next_link(&events).await;
    next_link(&events).await;
    let open = ask(&client, "open");
    link.request().await;
    drop(client);
    assert_eq!(link.try_request().await, None);
    assert!(open.await.unwrap().unwrap_err().is(DISCONNECTED));
    assert!(timeout(PATIENCE, events.recv()).await.unwrap().is_err());
}

#[tokio::test]
async fn the_other_side_of_the_pipe_cannot_act_as_the_user() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{
        Foundation::{ERROR_CANT_OPEN_ANONYMOUS, GetLastError},
        Security::{RevertToSelf, TOKEN_QUERY},
        System::{
            Pipes::ImpersonateNamedPipeClient,
            Threading::{GetCurrentThread, OpenThreadToken},
        },
    };

    let home = Home::new();
    let mut service = Service::listen(&home);
    let (_client, _events) = home.client_only();
    let link = service.welcome(0).await;
    let mut token = std::ptr::null_mut();
    // SAFETY: the pipe is open, and the thread becomes itself again before anything else runs.
    let (impersonated, opened, error) = unsafe {
        let impersonated = ImpersonateNamedPipeClient(link.0.get_ref().as_raw_handle());
        let opened = OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut token);
        let error = GetLastError();
        assert_ne!(RevertToSelf(), 0);
        (impersonated, opened, error)
    };
    assert_ne!(impersonated, 0);
    assert_eq!((opened, error), (0, ERROR_CANT_OPEN_ANONYMOUS));
}

#[test]
fn calls_can_move_between_threads() {
    fn movable<T: Send>(_: impl FnOnce(&'static dyn Daemon) -> T) {}
    movable(|daemon| call::<chat::BotsSave>(daemon, chat::BotInput::default()));
    movable(|daemon| call::<agents::List>(daemon, Default::default()));
}
