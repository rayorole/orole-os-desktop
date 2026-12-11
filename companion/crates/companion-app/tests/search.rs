//! Search over bots, code tasks, messages, settings and commands, with a daemon that answers as scripted.

use std::{sync::Arc, time::Duration};

use companion_app::{
    app::{App, Page, Route},
    shell::{self, Shell},
    ui,
};
use companion_client::{ClientEvent, Fake, LinkState, NOT_SENT};
use companion_protocol::{Method, RpcError, agents, automations, chat, policy, projects, sandbox, settings};
use companion_state::Tab;
use gpui_kit::{
    AppContext, Entity, Modifiers, Role, TestAppContext, VisualTestContext, base, px,
    test::{TestQueryExt, TestWindowExt},
};
use serde_json::{Value, json};

type Service = (Arc<Fake>, async_channel::Receiver<ClientEvent>);

fn daemon() -> Service {
    let (fake, events) = Fake::start();
    let bot = |id, name, at: i64| json!({ "id": id, "name": name, "config": {}, "lastMessage": { "role": "user", "text": "Hi", "at": at } });
    let bots = json!([bot("b1", "Chief", 2000), bot("b2", "Study", 1000)]);
    fake.on::<chat::BotsList>(move |_| Ok(bots.clone()));
    let at = "2099-01-01T00:00:00Z";
    let tasks = json!([{ "id": "t1", "title": "Fix the chief headings", "projectId": "p1", "status": "stopped", "startedAt": at, "updatedAt": at }]);
    fake.on::<agents::List>(move |_| Ok(tasks.clone()));
    fake.on::<projects::List>(|_| {
        Ok(json!([{ "id": "p1", "name": "website", "path": "C:\\code\\website" }]))
    });
    fake.on::<policy::PendingList>(|_| Ok(Value::Null));
    fake.on::<automations::ApprovalsList>(|_| Ok(Value::Null));
    fake.on::<sandbox::HandoffGet>(|params| Ok(json!({ "botId": params["botId"], "pending": false })));
    fake.on::<settings::List>(|_| Ok(json!({})));
    fake.on::<settings::Set>(|_| Ok(Value::Null));
    fake.on::<chat::MessagesSearch>(|params| Ok(hits(params["query"].as_str().unwrap_or_default())));
    fake.on::<chat::BotsArchived>(|_| {
        Ok(json!([{ "id": "b9", "name": "Chess club", "color": "green", "config": {} }]))
    });
    fake.on::<chat::BotsRestore>(|params| {
        Ok(json!({ "id": params["id"], "name": "Chess club", "config": {} }))
    });
    (fake, events)
}

/// One message that names what was asked, in bot b2.
fn hits(query: &str) -> Value {
    json!([{ "botId": "b2", "messageId": "m1", "seq": 4, "role": "user", "author": "", "at": 1000, "snippet": format!("about {query}") }])
}

struct Test<'a> {
    fake: Arc<Fake>,
    app: Entity<App>,
    cx: &'a mut VisualTestContext,
}

fn open((fake, events): Service, cx: &mut TestAppContext) -> Test<'_> {
    let daemon = fake.clone();
    let app = cx.update(|cx| {
        gpui_kit::init(cx);
        ui::init(cx);
        shell::init(cx);
        App::install(daemon, events, cx)
    });
    let shown = app.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let shell = cx.new(|cx| Shell::new(shown, window, cx));
        base::Root::new(shell, window, cx)
    });
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(gpui_kit::size(px(1100.), px(760.)));
    let mut test = Test { fake, app, cx };
    test.pass(100);
    test
}

impl Test<'_> {
    fn pass(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.render_frame(cx));
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.render_frame(cx));
    }

    fn press(&mut self, keys: &str) {
        for key in keys.split(' ') {
            self.cx.update(|window, cx| window.press(key, cx));
            self.pass(20);
        }
    }

    /// Types without waiting for the search of messages.
    fn write(&mut self, text: &str) {
        self.cx.update(|window, cx| window.input(text, cx));
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.render_frame(cx));
    }

    fn there(&mut self, name: &str) -> bool {
        self.cx.update(|window, _| window.try_find_by_label(name).is_some())
    }

    #[track_caller]
    fn sees(&mut self, name: &str) {
        assert!(self.there(name), "{name:?} is not there");
    }

    fn click(&mut self, name: &str) {
        let at = self.cx.update(|window, _| window.find_by_label(name).bounds()).center();
        self.cx.simulate_mouse_move(at, None, Modifiers::default());
        self.cx.simulate_click(at, Modifiers::default());
        self.pass(20);
    }

    fn route(&mut self) -> Route {
        self.app.read_with(self.cx, |app, _| app.route().clone())
    }

    fn calls<M: Method>(&self) -> Vec<Value> {
        self.fake.calls().into_iter().filter(|(name, _)| *name == M::NAME).map(|(_, params)| params).collect()
    }

    /// The names of the results, top to bottom.
    fn lines(&mut self) -> Vec<String> {
        let lines = self.cx.update(|window, _| window.find_all_by_role(Role::ListBoxOption));
        let lines = lines.iter().filter(|line| line.path().iter().any(|id| *id == "results".into()));
        lines.map(|line| line.label().unwrap_or_default().to_string()).collect()
    }

    /// What the results say under their names.
    fn details(&mut self) -> Vec<String> {
        let lines = self.cx.update(|window, _| window.find_all_by_role(Role::ListBoxOption));
        let lines = lines.iter().filter(|line| line.path().iter().any(|id| *id == "results".into()));
        lines.filter_map(|line| line.description().map(str::to_owned)).collect()
    }

    fn is_open(&mut self) -> bool {
        self.cx.update(|window, _| !window.find_all("search-panel").is_empty())
    }

    /// The name above a group of results.
    fn group(&mut self, name: &'static str) -> bool {
        self.cx.update(|window, _| window.find_all(name).iter().any(|it| it.role() == Some(Role::Label)))
    }

    fn open_search(&mut self) {
        self.press("ctrl-k");
        assert!(self.is_open());
    }
}

#[gpui_kit::test]
fn ctrl_k_finds_bots_and_code_tasks(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.open_search();
    test.write("chief");
    let lines = test.lines();
    assert_eq!(lines[..2], ["Chief", "Fix the chief headings"], "{lines:?}");
    assert!(test.group("Bots") && test.group("Code tasks"));
}

#[gpui_kit::test]
fn messages_are_asked_for_once_typing_pauses(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.open_search();
    test.write("c");
    test.pass(100);
    test.write("h");
    test.pass(100);
    assert!(test.calls::<chat::MessagesSearch>().is_empty(), "not while typing");
    test.sees("Looking in messages");
    test.pass(60);
    let asked = test.calls::<chat::MessagesSearch>();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["query"], "ch");
    assert!(test.group("Messages"));
    assert!(test.lines().contains(&"Study".to_owned()), "the bot of the message");
    assert!(test.details().contains(&"about ch".to_owned()));
    assert!(!test.there("Looking in messages"));
}

#[gpui_kit::test]
fn an_answer_to_an_older_question_is_dropped(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.hold::<chat::MessagesSearch>();
    let mut test = open((fake, events), cx);
    test.open_search();
    test.write("old");
    test.pass(200);
    test.press("backspace backspace backspace");
    test.write("new");
    test.pass(200);
    assert_eq!(test.calls::<chat::MessagesSearch>().len(), 2);
    test.fake.on::<chat::MessagesSearch>(|params| Ok(hits(params["query"].as_str().unwrap_or_default())));
    test.pass(20);
    let said = test.details();
    assert!(said.contains(&"about new".to_owned()), "{said:?}");
    assert!(!said.contains(&"about old".to_owned()), "{said:?}");
}

#[gpui_kit::test]
fn settings_commands_and_then_archived_bots_with_restore(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<chat::MessagesSearch>(|_| Ok(json!([])));
    let mut test = open((fake, events), cx);
    test.open_search();
    test.write("look");
    test.pass(200);
    assert_eq!(test.lines()[0], "Look");
    assert!(test.group("Settings"));
    assert!(!test.details().contains(&"Settings".to_owned()), "the group already says so");
    test.press("enter");
    assert_eq!(test.route(), Route::Page(Page::Settings(Tab::Look)));
    assert!(!test.is_open());

    test.open_search();
    test.write("new");
    test.pass(200);
    assert!(test.group("Commands"));
    test.press("escape");

    test.open_search();
    test.write("c");
    test.pass(200);
    let lines = test.lines();
    assert_eq!(lines.last().map(String::as_str), Some("Chess club"), "{lines:?}");
    assert!(test.group("Archived bots"));
    test.click("Restore");
    assert_eq!(test.calls::<chat::BotsRestore>(), [json!({ "id": "b9" })]);
    assert_eq!(test.route(), Route::Bot("b9".into()));
    test.sees("Chess club is back.");
}

#[gpui_kit::test]
fn arrows_choose_and_enter_opens(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.open_search();
    test.write("chief");
    test.pass(200);
    test.press("down enter");
    assert_eq!(test.route(), Route::Task("t1".into()));
    test.open_search();
    test.write("chief");
    test.pass(200);
    test.press("down up enter");
    assert_eq!(test.route(), Route::Bot("b1".into()));
}

#[gpui_kit::test]
fn a_first_line_not_chosen_by_hand_gives_way_to_messages(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.open_search();
    test.write("set");
    test.pass(50);
    assert_eq!(test.lines().first().map(String::as_str), Some("Settings"), "before the messages");
    test.pass(600);
    test.press("enter");
    assert_eq!(test.route(), Route::Bot("b2".into()), "the first line once they are there");
}

#[gpui_kit::test]
fn escape_closes_and_gives_the_focus_back(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    let before = test.cx.update(|window, cx| window.focused(cx));
    assert!(before.is_some(), "the message box has the focus");
    test.open_search();
    assert_ne!(test.cx.update(|window, cx| window.focused(cx)), before);
    test.press("escape");
    assert!(!test.is_open());
    assert_eq!(test.cx.update(|window, cx| window.focused(cx)), before);
}

#[gpui_kit::test]
fn empty_loading_nothing_and_failed(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<chat::MessagesSearch>(|_| Err(RpcError::new("internal", "the index is being built")));
    let mut test = open((fake, events), cx);
    test.click("Search");
    assert!(test.is_open(), "the button beside the name opens it too");
    assert_eq!(test.lines()[..3], ["New", "New bot", "New code task"], "where to go, with nothing typed");
    test.write("zzz");
    test.sees("Looking in messages");
    test.pass(200);
    test.sees("Messages could not be searched. The index is being built.");
    test.fake.on::<chat::MessagesSearch>(|_| Ok(json!([])));
    test.write("q");
    test.pass(200);
    test.sees("Nothing found for \u{201c}zzzq\u{201d}.");
}

#[gpui_kit::test]
fn without_the_service_messages_are_asked_again_once_it_is_back(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<chat::MessagesSearch>(|_| {
        Err(RpcError::new(NOT_SENT, "The service is not connected. Nothing was sent."))
    });
    let mut test = open((fake, events), cx);
    test.open_search();
    test.write("ch");
    test.pass(200);
    test.sees("Messages can be searched again once the service is back.");
    test.fake.on::<chat::MessagesSearch>(|params| Ok(hits(params["query"].as_str().unwrap_or_default())));
    let version = companion_app::app::SERVICE_VERSION.into();
    test.fake.push(ClientEvent::Link(LinkState::Ready { version, pid: 2 }));
    test.pass(200);
    assert!(test.details().contains(&"about ch".to_owned()), "{:?}", test.details());
    assert!(!test.there("Messages can be searched again once the service is back."));
}

#[gpui_kit::test]
fn ctrl_n_goes_home_and_ctrl_comma_to_settings(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.press("ctrl-,");
    assert_eq!(test.route(), Route::Page(Page::Settings(Tab::General)));
    test.press("ctrl-n");
    assert_eq!(test.route(), Route::Home);
}

/// The installed service can carry this app's version and still not know the newer methods.
#[gpui_kit::test]
fn a_service_that_does_not_know_search_is_older(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    let unknown = |method: &str| RpcError::new("not_found", format!("unknown method {method}"));
    fake.on::<chat::MessagesSearch>(move |_| Err(unknown(chat::MessagesSearch::NAME)));
    fake.on::<chat::BotsArchived>(move |_| Err(unknown(chat::BotsArchived::NAME)));
    let mut test = open((fake, events), cx);
    let version = companion_app::app::SERVICE_VERSION;
    test.fake.push(ClientEvent::Link(LinkState::Ready { version: version.into(), pid: 2 }));
    test.pass(100);
    assert!(!test.there("Restart the service?"), "the same version alone says nothing");

    test.open_search();
    test.write("chess");
    test.pass(400);
    test.sees("Restart the service?");
    test.sees(&format!("Version: {version}, an earlier build than this app"));
    test.click("Not now");
    test.sees("The service is older than this app. Some things wait for a restart.");
}

#[gpui_kit::test]
fn a_missing_message_is_not_an_older_service(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<chat::MessagesSearch>(|_| Err(RpcError::new("not_found", "No such bot")));
    let mut test = open((fake, events), cx);
    test.open_search();
    test.write("chess");
    test.pass(400);
    test.sees("Messages could not be searched. No such bot.");
    assert!(!test.there("Restart the service?"));
}
