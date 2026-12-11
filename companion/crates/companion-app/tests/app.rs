//! The app entity against a daemon that answers as scripted.

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use companion_app::{
    app::{App, AppEvent, Page, Route},
    ui::Mode,
};
use companion_client::{ClientEvent, DISCONNECTED, Fake, LinkState, NOT_SENT};
use companion_protocol::{
    DaemonEvent, Method, RpcError, agents, automations, chat, policy, projects, sandbox, settings,
};
use companion_state::{Changes, Tab, Target};
use gpui_kit::{AppContext, Entity, TestAppContext};
use serde_json::{Value, json};

fn daemon() -> (Arc<Fake>, async_channel::Receiver<ClientEvent>) {
    let (fake, events) = Fake::start();
    fake.on::<chat::BotsList>(|_| Ok(json!([bot("b1", "Chief", true), bot("b2", "Study", false)])));
    fake.on::<agents::List>(|_| Ok(Value::Null));
    fake.on::<projects::List>(|_| Ok(Value::Null));
    fake.on::<policy::PendingList>(|_| Ok(Value::Null));
    fake.on::<automations::ApprovalsList>(|_| Ok(Value::Null));
    fake.on::<sandbox::HandoffGet>(|params| Ok(json!({ "botId": params["botId"], "pending": false })));
    fake.on::<settings::List>(|_| Ok(json!({})));
    fake.on::<settings::Set>(|_| Ok(Value::Null));
    (fake, events)
}

fn bot(id: &str, name: &str, computer: bool) -> Value {
    json!({ "id": id, "name": name, "config": { "computer": computer } })
}

fn task(id: usize) -> Value {
    json!({ "id": format!("t{id}"), "title": format!("Task {id}"), "createdAt": "2026-12-01T10:00:00Z" })
}

type Seen = Rc<RefCell<Vec<AppEvent>>>;

fn start(
    fake: &Arc<Fake>,
    events: async_channel::Receiver<ClientEvent>,
    cx: &mut TestAppContext,
) -> (Entity<App>, Seen) {
    let fake = fake.clone();
    let app = cx.update(|cx| cx.new(|cx| App::new(fake, events, cx)));
    let seen = Seen::default();
    let log = seen.clone();
    cx.update(|cx| {
        cx.subscribe(&app, move |_, event: &AppEvent, _| log.borrow_mut().push(event.clone())).detach()
    });
    cx.run_until_parked();
    (app, seen)
}

fn count<M: Method>(fake: &Fake) -> usize {
    fake.calls().iter().filter(|(name, _)| *name == M::NAME).count()
}

fn saved(fake: &Fake, key: &str) -> Vec<Value> {
    let calls = fake.calls().into_iter();
    calls
        .filter(|(name, params)| *name == settings::Set::NAME && params["key"] == key)
        .map(|(_, params)| params["value"].clone())
        .collect()
}

fn pass(cx: &mut TestAppContext, time: Duration) {
    cx.executor().advance_clock(time);
    cx.run_until_parked();
}

fn ready() -> ClientEvent {
    ClientEvent::Link(LinkState::Ready { version: "fake".into(), pid: 2 })
}

#[gpui_kit::test]
fn loads_everything_once_when_the_daemon_is_ready(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.push(ClientEvent::Link(LinkState::Connecting));
    let (app, _) = start(&fake, events, cx);
    assert!(fake.calls().is_empty(), "nothing is asked before the link is there");
    assert!(!app.read_with(cx, |app, _| app.loaded(Changes::BOTS)));

    fake.push(ready());
    pass(cx, Duration::from_millis(50));
    app.read_with(cx, |app, _| {
        assert_eq!(app.store().bot("b1").unwrap().name, "Chief");
        assert!(app.loaded(Changes::all() - Changes::CHAT));
    });
    let counts = [
        count::<chat::BotsList>(&fake),
        count::<agents::List>(&fake),
        count::<projects::List>(&fake),
        count::<policy::PendingList>(&fake),
        count::<automations::ApprovalsList>(&fake),
        count::<settings::List>(&fake),
    ];
    assert_eq!(counts, [1; 6]);
    let asked: Vec<_> =
        fake.calls().into_iter().filter(|(name, _)| *name == sandbox::HandoffGet::NAME).collect();
    assert_eq!(asked, [(sandbox::HandoffGet::NAME, json!({ "botId": "b1" }))], "only bots with a computer");
}

#[gpui_kit::test]
fn fetches_every_page_of_the_tasks(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<agents::List>(|params| {
        let (from, limit) =
            (params["offset"].as_u64().unwrap() as usize, params["limit"].as_u64().unwrap() as usize);
        Ok((from..(from + limit).min(1200)).map(task).collect())
    });
    let (app, _) = start(&fake, events, cx);
    app.read_with(cx, |app, _| {
        assert!(app.store().task("t0").is_some() && app.store().task("t1199").is_some());
    });
    assert_eq!(count::<agents::List>(&fake), 3);
}

#[gpui_kit::test]
fn fetches_again_after_a_reconnect(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    let (app, seen) = start(&fake, events, cx);
    fake.push(ClientEvent::Link(LinkState::Restarting { attempt: 1 }));
    pass(cx, Duration::from_millis(50));
    assert!(seen.borrow().contains(&AppEvent::Link));
    assert!(app.read_with(cx, |app, _| app.store().bot("b1").is_some()), "what was there stays on screen");
    assert_eq!(count::<chat::BotsList>(&fake), 1, "nothing is asked while the link is gone");

    fake.on::<chat::BotsList>(|_| Ok(json!([bot("b3", "Scout", false)])));
    fake.push(ready());
    pass(cx, Duration::from_millis(50));
    app.read_with(cx, |app, _| {
        assert!(app.store().bot("b3").is_some() && app.store().bot("b1").is_none());
        assert_eq!(app.link(), &LinkState::Ready { version: "fake".into(), pid: 2 });
    });
}

#[gpui_kit::test]
fn an_answer_from_before_the_link_was_lost_does_not_count(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.hold::<chat::BotsList>();
    let (app, _) = start(&fake, events, cx);
    fake.push(ClientEvent::Link(LinkState::Connecting));
    pass(cx, Duration::from_millis(50));
    fake.push(ready());
    pass(cx, Duration::from_millis(50));
    assert_eq!(count::<chat::BotsList>(&fake), 2, "asked again, though the first never answered");
    fake.on::<chat::BotsList>(|_| Ok(json!([bot("b1", "Chief", false)])));
    pass(cx, Duration::from_millis(50));
    assert!(app.read_with(cx, |app, _| app.loaded(Changes::BOTS)));
    assert_eq!(count::<chat::BotsList>(&fake), 2);
}

#[gpui_kit::test]
fn a_list_that_fails_is_tried_again_later(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<projects::List>(|_| Err(RpcError::new("internal", "busy")));
    let (app, _) = start(&fake, events, cx);
    assert_eq!(count::<projects::List>(&fake), 1);
    assert!(!app.read_with(cx, |app, _| app.loaded(Changes::PROJECTS)));
    pass(cx, Duration::from_millis(500));
    assert_eq!(count::<projects::List>(&fake), 1, "not at once");
    fake.on::<projects::List>(|_| Ok(Value::Null));
    pass(cx, Duration::from_secs(5));
    assert!(app.read_with(cx, |app, _| app.loaded(Changes::PROJECTS)));
}

#[gpui_kit::test]
fn a_burst_of_events_is_told_in_a_few_steps(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    let (app, seen) = start(&fake, events, cx);
    seen.borrow_mut().clear();
    for number in 0..2000 {
        let session = serde_json::from_value(task(number)).unwrap();
        fake.push(ClientEvent::Daemon(DaemonEvent::AgentUpdated(Box::new(session))));
    }
    for _ in 0..200 {
        pass(cx, Duration::from_millis(16));
    }
    assert!(app.read_with(cx, |app, _| app.store().task("t1999").is_some()));
    let told = seen.borrow().len();
    assert!((1..=200).contains(&told), "{told} events for the views");
    assert!(
        seen.borrow()
            .iter()
            .all(|event| matches!(event, AppEvent::Data(changes) if !changes.contains(Changes::BOTS))),
        "views that show bots are left alone"
    );
}

#[gpui_kit::test]
fn goes_to_a_place_and_back(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    let (app, seen) = start(&fake, events, cx);
    let route = |cx: &mut TestAppContext| app.read_with(cx, |app, _| app.route().clone());
    assert_eq!(route(cx), Route::Home);
    app.update(cx, |app, cx| {
        app.go(Route::Bot("b1".into()), cx);
        app.go(Route::Bot("b1".into()), cx);
        app.go(Route::Page(Page::Settings(Tab::Look)), cx);
    });
    assert_eq!(
        seen.borrow().iter().filter(|event| **event == AppEvent::Route).count(),
        2,
        "staying is not going"
    );
    app.update(cx, |app, cx| app.back(cx));
    assert_eq!(route(cx), Route::Bot("b1".into()));
    app.update(cx, |app, cx| app.back(cx));
    app.update(cx, |app, cx| app.back(cx));
    assert_eq!(route(cx), Route::Home);
}

#[gpui_kit::test]
fn what_was_looked_at_is_saved_once_after_a_moment(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<chat::BotsList>(|_| {
        let at = 1_900_000_000_000_i64;
        let last = json!({ "id": "m1", "botId": "b1", "seq": 4, "role": "assistant", "createdAt": at, "status": "done" });
        Ok(json!([{ "id": "b1", "name": "Chief", "lastMessage": last }]))
    });
    let (app, _) = start(&fake, events, cx);
    pass(cx, Duration::from_secs(5));
    let before = saved(&fake, "companion.seen").len();
    let session = json!({
        "id": "t1", "title": "Fix it", "status": "completed", "createdAt": "2026-12-01T10:00:00Z",
        "updatedAt": "2036-12-01T10:00:00Z", "endedAt": "2036-12-01T10:00:00Z",
    });
    let session = serde_json::from_value(session).unwrap();
    fake.push(ClientEvent::Daemon(DaemonEvent::AgentUpdated(Box::new(session))));
    pass(cx, Duration::from_millis(50));
    app.update(cx, |app, cx| app.go(Route::Task("t1".into()), cx));
    pass(cx, Duration::from_secs(5));
    let behind = saved(&fake, "companion.seen").len();
    app.update(cx, |app, cx| app.set_in_front(true, cx));
    pass(cx, Duration::from_millis(100));
    assert_eq!(saved(&fake, "companion.seen").len(), behind, "not at once");
    pass(cx, Duration::from_secs(5));
    assert_eq!(saved(&fake, "companion.seen").len(), behind + 1);
    assert!(behind <= before + 1);
    assert_eq!(app.read_with(cx, |app, _| app.target()), Some(Target::Task("t1".into())));
}

#[gpui_kit::test]
fn the_look_is_read_saved_and_keeps_what_it_does_not_know(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<settings::List>(|_| {
        Ok(json!({ "companion.ui": { "theme": "Moss", "mode": "dark", "later": [1, 2] }, "other": "x" }))
    });
    let (app, seen) = start(&fake, events, cx);
    assert!(seen.borrow().contains(&AppEvent::Ui));
    app.read_with(cx, |app, _| assert_eq!((app.ui().theme.as_str(), app.ui().mode()), ("Moss", Mode::Dark)));

    app.update(cx, |app, cx| app.change_ui(|ui| ui.theme = "Plum".into(), cx));
    app.update(cx, |app, cx| app.reset_theme(cx));
    app.read_with(cx, |app, _| assert_eq!(app.ui().theme, "Companion"));
    assert!(saved(&fake, "companion.ui").is_empty());
    pass(cx, Duration::from_secs(5));
    assert_eq!(
        saved(&fake, "companion.ui"),
        [json!({ "theme": "Companion", "mode": "dark", "later": [1, 2] })]
    );
}

/// With the settings on their way: they come with the next `on::<settings::List>`.
fn start_without_settings(cx: &mut TestAppContext) -> (Arc<Fake>, Entity<App>, Seen) {
    let (fake, events) = daemon();
    fake.hold::<settings::List>();
    let (app, seen) = start(&fake, events, cx);
    (fake, app, seen)
}

fn stored(fake: &Fake) {
    fake.on::<settings::List>(|_| {
        Ok(json!({ "companion.ui": { "theme": "Moss", "mode": "dark", "later": 1 } }))
    });
}

#[gpui_kit::test]
fn a_change_before_the_stored_look_is_known_keeps_the_rest_of_it(cx: &mut TestAppContext) {
    let (fake, app, seen) = start_without_settings(cx);
    app.update(cx, |app, cx| app.change_ui(|ui| ui.theme = "Plum".into(), cx));
    assert_eq!(app.read_with(cx, |app, _| app.ui().theme.clone()), "Plum", "shown at once");
    let other = settings::Setting { key: "other".into(), value: json!("x") };
    fake.push(ClientEvent::Daemon(DaemonEvent::SettingsChanged(other)));
    pass(cx, Duration::from_secs(5));
    assert!(saved(&fake, "companion.ui").is_empty(), "what is stored is not known yet");
    assert_eq!(seen.borrow().iter().filter(|event| **event == AppEvent::Ui).count(), 1);

    stored(&fake);
    pass(cx, Duration::from_millis(50));
    app.read_with(cx, |app, _| assert_eq!((app.ui().theme.as_str(), app.ui().mode()), ("Plum", Mode::Dark)));
    pass(cx, Duration::from_secs(5));
    assert_eq!(saved(&fake, "companion.ui"), [json!({ "theme": "Plum", "mode": "dark", "later": 1 })]);
}

#[gpui_kit::test]
fn a_reset_before_the_stored_look_is_known_counts(cx: &mut TestAppContext) {
    let (fake, app, _) = start_without_settings(cx);
    app.update(cx, |app, cx| app.reset_theme(cx));
    stored(&fake);
    pass(cx, Duration::from_millis(50));
    app.read_with(cx, |app, _| {
        assert_eq!((app.ui().theme.as_str(), app.ui().mode()), ("Companion", Mode::Dark));
    });
    pass(cx, Duration::from_secs(5));
    assert_eq!(saved(&fake, "companion.ui"), [json!({ "theme": "Companion", "mode": "dark", "later": 1 })]);
}

#[gpui_kit::test]
fn a_change_to_an_empty_service_is_saved_too(cx: &mut TestAppContext) {
    let (fake, app, _) = start_without_settings(cx);
    app.update(cx, |app, cx| app.change_ui(|ui| ui.theme = "Plum".into(), cx));
    fake.on::<settings::List>(|_| Ok(json!({})));
    pass(cx, Duration::from_millis(50));
    pass(cx, Duration::from_secs(5));
    assert_eq!(saved(&fake, "companion.ui"), [json!({ "theme": "Plum", "mode": "windows" })]);
}

#[gpui_kit::test]
fn the_old_look_does_not_come_back_while_the_new_one_is_saved(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    stored(&fake);
    let (app, seen) = start(&fake, events, cx);
    app.update(cx, |app, cx| app.change_ui(|ui| ui.theme = "Plum".into(), cx));
    pass(cx, Duration::from_secs(5));
    assert_eq!(saved(&fake, "companion.ui").len(), 1);
    seen.borrow_mut().clear();
    let set = |key: &str, value| {
        let setting = settings::Setting { key: key.into(), value };
        fake.push(ClientEvent::Daemon(DaemonEvent::SettingsChanged(setting)));
    };
    let theme = |cx: &mut TestAppContext| app.read_with(cx, |app, _| app.ui().theme.clone());
    set("other", json!("x"));
    pass(cx, Duration::from_millis(50));
    assert_eq!(theme(cx), "Plum");
    set("companion.ui", json!({ "theme": "Plum", "mode": "dark", "later": 1 }));
    pass(cx, Duration::from_millis(50));
    assert_eq!(theme(cx), "Plum");
    assert!(!seen.borrow().contains(&AppEvent::Ui), "nothing is painted again");
    set("companion.ui", json!({ "theme": "Cobalt" }));
    pass(cx, Duration::from_millis(50));
    assert_eq!(theme(cx), "Cobalt", "a change from outside still shows");
}

#[gpui_kit::test]
fn an_older_save_does_not_come_back_while_a_newer_one_is_on_its_way(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    stored(&fake);
    let (app, seen) = start(&fake, events, cx);
    fake.hold::<settings::Set>();
    app.update(cx, |app, cx| app.change_ui(|ui| ui.theme = "Plum".into(), cx));
    pass(cx, Duration::from_secs(1));
    app.update(cx, |app, cx| app.change_ui(|ui| ui.theme = "Rose".into(), cx));
    pass(cx, Duration::from_secs(1));
    assert_eq!(saved(&fake, "companion.ui").len(), 2, "both are on their way");
    seen.borrow_mut().clear();
    let plum =
        settings::Setting { key: "companion.ui".into(), value: json!({ "theme": "Plum", "mode": "dark" }) };
    fake.push(ClientEvent::Daemon(DaemonEvent::SettingsChanged(plum)));
    pass(cx, Duration::from_millis(50));
    let theme = |cx: &mut TestAppContext| app.read_with(cx, |app, _| app.ui().theme.clone());
    assert_eq!(theme(cx), "Rose");
    assert!(!seen.borrow().contains(&AppEvent::Ui), "the older look is not painted for a moment");
    fake.on::<settings::Set>(|_| Ok(Value::Null));
    let rose =
        settings::Setting { key: "companion.ui".into(), value: json!({ "theme": "Rose", "mode": "dark" }) };
    fake.push(ClientEvent::Daemon(DaemonEvent::SettingsChanged(rose)));
    pass(cx, Duration::from_secs(5));
    assert_eq!(theme(cx), "Rose");
    assert_eq!(saved(&fake, "companion.ui").len(), 2);
}

/// The service starts with `kept` and keeps what is set; a save fails with `lost`, after it was stored or not.
fn keeps(fake: &Fake, kept: Value, lost: &'static str, stores: bool) {
    let kept = Arc::new(std::sync::Mutex::new(kept));
    let read = kept.clone();
    fake.on::<settings::List>(move |_| Ok(read.lock().unwrap().clone()));
    fake.on::<settings::Set>(move |params| {
        if stores {
            kept.lock().unwrap()[params["key"].as_str().unwrap()] = params["value"].clone();
        }
        Err(RpcError::new(lost, "gone"))
    });
}

#[gpui_kit::test]
fn a_save_that_did_not_arrive_is_made_again_after_the_reconnect(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    keeps(&fake, json!({ "companion.ui": { "theme": "Moss" } }), DISCONNECTED, false);
    let (app, _) = start(&fake, events, cx);
    app.update(cx, |app, cx| app.change_ui(|ui| ui.theme = "Plum".into(), cx));
    pass(cx, Duration::from_secs(5));
    assert_eq!(saved(&fake, "companion.ui").len(), 1);
    fake.push(ClientEvent::Link(LinkState::Connecting));
    pass(cx, Duration::from_millis(50));
    fake.on::<settings::Set>(|_| Ok(Value::Null));
    fake.push(ready());
    pass(cx, Duration::from_millis(50));
    pass(cx, Duration::from_secs(5));
    assert_eq!(app.read_with(cx, |app, _| app.ui().theme.clone()), "Plum");
    assert_eq!(saved(&fake, "companion.ui").len(), 2, "the list shows that it never arrived");
}

#[gpui_kit::test]
fn a_save_that_never_left_goes_out_after_the_reconnect(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    let (app, _) = start(&fake, events, cx);
    let wait = Duration::from_secs(5);

    fake.push(ClientEvent::Link(LinkState::Connecting));
    pass(cx, Duration::from_millis(50));
    fake.on::<settings::Set>(|_| Err(RpcError::new(NOT_SENT, "no link")));
    app.update(cx, |app, cx| app.change_ui(|ui| ui.theme = "Moss".into(), cx));
    pass(cx, wait);
    // It arrived, but the answer did not.
    keeps(&fake, json!({}), DISCONNECTED, true);
    fake.push(ready());
    pass(cx, Duration::from_millis(50));
    pass(cx, wait);
    assert_eq!(saved(&fake, "companion.ui").len(), 2);
    assert_eq!(
        app.read_with(cx, |app, _| app.ui().theme.clone()),
        "Moss",
        "the older saved look does not win"
    );

    fake.push(ClientEvent::Link(LinkState::Connecting));
    fake.push(ready());
    pass(cx, Duration::from_millis(50));
    pass(cx, wait);
    assert_eq!(saved(&fake, "companion.ui").len(), 2, "what may have arrived is not sent twice");
}

#[gpui_kit::test]
fn a_change_just_before_closing_is_saved(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    let (app, _) = start(&fake, events, cx);
    app.update(cx, |app, cx| app.change_ui(|ui| ui.theme = "Moss".into(), cx));
    assert!(saved(&fake, "companion.ui").is_empty());
    cx.quit();
    assert_eq!(saved(&fake, "companion.ui").len(), 1);
}
