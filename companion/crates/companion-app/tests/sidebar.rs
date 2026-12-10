//! The sidebar, the line at the top and the pages, with a daemon that answers as scripted.

use std::{sync::Arc, time::Duration};

use companion_app::{
    app::{App, Page, Route, Start},
    shell::{self, Shell},
    ui,
};
use companion_client::{ClientEvent, DISCONNECTED, Fake, NOT_SENT};
use companion_protocol::{
    DaemonEvent, Method, RpcError, agents, automations, chat, policy, projects, sandbox, settings,
};
use companion_state::Tab;
use gpui_kit::{
    AppContext, Entity, Modifiers, MouseButton, Pixels, Role, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, base, point, px,
    test::{TestQueryExt, TestWindowExt},
};
use serde_json::{Value, json};

fn bot(id: &str, name: &str, at: i64) -> Value {
    json!({ "id": id, "name": name, "config": {}, "lastMessage": { "role": "user", "text": "Hi", "at": at } })
}

/// In the project "website". Never old, and the higher `age` is, the lower it stands.
fn task(id: &str, title: &str, age: i64) -> Value {
    let at = format!("2099-01-01T00:{:02}:00Z", 59 - age);
    json!({
        "id": id, "title": title, "projectId": "p1", "status": "stopped",
        "startedAt": at, "updatedAt": at,
    })
}

fn with(mut value: Value, more: Value) -> Value {
    value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    value
}

fn daemon(bots: Value, tasks: Value) -> (Arc<Fake>, async_channel::Receiver<ClientEvent>) {
    let (fake, events) = Fake::start();
    fake.on::<chat::BotsList>(move |_| Ok(bots.clone()));
    fake.on::<agents::List>(move |_| Ok(tasks.clone()));
    fake.on::<projects::List>(|_| {
        Ok(json!([{ "id": "p1", "name": "website", "path": "C:\\code\\website" }]))
    });
    fake.on::<policy::PendingList>(|_| Ok(Value::Null));
    fake.on::<automations::ApprovalsList>(|_| Ok(Value::Null));
    fake.on::<sandbox::HandoffGet>(|params| Ok(json!({ "botId": params["botId"], "pending": false })));
    fake.on::<settings::List>(|_| Ok(json!({})));
    fake.on::<settings::Set>(|_| Ok(Value::Null));
    (fake, events)
}

struct Test<'a> {
    fake: Arc<Fake>,
    app: Entity<App>,
    cx: &'a mut VisualTestContext,
}

fn open(
    (fake, events): (Arc<Fake>, async_channel::Receiver<ClientEvent>),
    cx: &mut TestAppContext,
) -> Test<'_> {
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
    cx.simulate_resize(gpui_kit::size(px(1000.), px(640.)));
    let mut test = Test { fake, app, cx };
    test.pass(100);
    test
}

/// Two bots and two tasks, the newest first.
fn some(cx: &mut TestAppContext) -> Test<'_> {
    let bots = json!([bot("b1", "Chief", 2000), bot("b2", "Study", 1000)]);
    let tasks = json!([task("t1", "Fix the export", 1), task("t2", "Faster uploads", 2)]);
    open(daemon(bots, tasks), cx)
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

    fn write(&mut self, text: &str) {
        self.cx.update(|window, cx| window.input(text, cx));
        self.pass(20);
    }

    fn place(&mut self, name: &str) -> gpui_kit::Bounds<Pixels> {
        self.cx.update(|window, _| window.find_by_label(name).bounds())
    }

    fn there(&mut self, name: &str) -> bool {
        self.cx.update(|window, _| window.try_find_by_label(name).is_some())
    }

    fn click(&mut self, name: &str) {
        let at = self.place(name).center();
        self.cx.simulate_mouse_move(at, None, Modifiers::default());
        self.cx.simulate_click(at, Modifiers::default());
        self.pass(20);
    }

    fn right_click(&mut self, name: &str) {
        let at = self.place(name).center();
        self.cx.simulate_mouse_move(at, None, Modifiers::default());
        self.cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        self.cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        self.pass(20);
    }

    fn hover(&mut self, name: &str) {
        let at = self.place(name).center();
        self.cx.simulate_mouse_move(at, None, Modifiers::default());
        self.pass(20);
    }

    fn away(&mut self) {
        self.cx.simulate_mouse_move(point(px(700.), px(500.)), None, Modifiers::default());
        self.pass(20);
    }

    /// The names of the rows in the list, from top to bottom.
    fn rows(&mut self) -> Vec<String> {
        self.cx.update(|window, _| {
            let mut rows = window.find_all_by_role(Role::ListBoxOption);
            rows.sort_by_key(|row| f32::from(row.bounds().top()) as i32);
            rows.iter().filter_map(|row| row.label().map(str::to_owned)).collect()
        })
    }

    fn route(&mut self) -> Route {
        self.app.read_with(self.cx, |app, _| app.route().clone())
    }

    /// The calls of `M` so far.
    fn calls<M: Method>(&self) -> Vec<Value> {
        self.fake.calls().into_iter().filter(|(name, _)| *name == M::NAME).map(|(_, params)| params).collect()
    }

    fn saved(&self, key: &str) -> Option<Value> {
        let calls = self.calls::<settings::Set>();
        calls.into_iter().rfind(|params| params["key"] == key).map(|params| params["value"].clone())
    }

    fn push(&mut self, event: DaemonEvent) {
        self.fake.push(ClientEvent::Daemon(event));
        self.pass(50);
    }
}

fn no(message: &str) -> Result<Value, RpcError> {
    Err(RpcError::new("internal", message))
}

#[gpui_kit::test]
fn bots_and_code_tasks_have_their_own_section(cx: &mut TestAppContext) {
    let mut test = some(cx);
    assert_eq!(test.rows(), ["Chief", "Study", "Fix the export", "Faster uploads"]);
    let order = ["Bots", "Chief", "Study", "Code tasks", "website", "Fix the export", "Faster uploads"];
    let tops: Vec<f32> = order.iter().map(|name| test.place(name).top().into()).collect();
    assert!(tops.is_sorted(), "{tops:?}");

    test.click("New bot");
    assert_eq!(test.route(), Route::NewBot);
    test.click("New code task");
    assert_eq!(test.route(), Route::Home);
    assert_eq!(test.app.read_with(test.cx, |app, _| app.start()), Start::Task);
    test.click("New");
    assert_eq!(test.app.read_with(test.cx, |app, _| app.start()), Start::Bot);
}

#[gpui_kit::test]
fn empty_sections_say_so_once_they_are_loaded(cx: &mut TestAppContext) {
    let (fake, events) = daemon(Value::Null, Value::Null);
    fake.hold::<chat::BotsList>();
    let mut test = open((fake, events), cx);
    assert!(!test.there("No bots yet") && test.there("No code tasks yet"));
    test.fake.on::<chat::BotsList>(|_| Ok(json!([])));
    test.pass(50);
    assert!(test.there("No bots yet"));
}

#[gpui_kit::test]
fn a_very_long_name_stays_on_one_line_beside_its_mark(cx: &mut TestAppContext) {
    let long = "Ümlaut 🧪 שלום ".repeat(14);
    let long = long.trim();
    let waits = with(task("t1", &long.replace("Ü", "T"), 1), json!({ "status": "needs-you" }));
    let mut asks = bot("b1", long, 1000);
    asks["lastMessage"] = json!({ "role": "assistant", "text": "Which one?", "at": 1000, "awaiting": true });
    let mut test = open(daemon(json!([asks]), json!([waits])), cx);
    let (row, name) = (test.place(long), long.to_owned());
    assert_eq!(row.size, gpui_kit::size(px(223.), px(31.)));
    test.cx.update(|window, _| {
        assert_eq!(window.find_by_label(&name).description(), Some("Needs you"));
        let marks = window.find_all("mark");
        assert_eq!(marks.len(), 2);
        assert_eq!(
            (marks[0].bounds().size.width, marks[0].bounds().right()),
            (px(16.), row.right() - px(8.))
        );
        assert_eq!(marks[1].bounds().left(), row.left() + px(8.), "a task has its mark in front");
    });
}

#[gpui_kit::test]
fn only_the_rows_in_view_are_drawn(cx: &mut TestAppContext) {
    let bots: Vec<_> = (0..400).map(|n| bot(&format!("b{n}"), &format!("Bot {n}"), 10_000 - n)).collect();
    let mut test = open(daemon(json!(bots), Value::Null), cx);
    let drawn = test.rows();
    assert_eq!(drawn[0], "Bot 0");
    assert!((10..60).contains(&drawn.len()), "{} rows", drawn.len());

    let at = test.place("Bot 3").center();
    test.cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), px(-6200.))),
        ..Default::default()
    });
    test.pass(20);
    let drawn = test.rows();
    assert!(drawn.contains(&"Bot 205".to_owned()) && !drawn.contains(&"Bot 0".to_owned()), "{drawn:?}");
    assert!(drawn.len() < 60);

    test.app.update(test.cx, |app, cx| app.go(Route::Bot("b399".into()), cx));
    test.pass(20);
    let list = test.place("Bots and code tasks");
    let row = test.place("Bot 399");
    assert!(list.contains(&row.center()), "what is opened comes into view");
}

#[gpui_kit::test]
fn the_order_waits_while_the_pointer_is_over_the_list(cx: &mut TestAppContext) {
    let mut test = some(cx);
    test.hover("Chief");
    test.fake.on::<chat::BotsList>(|_| Ok(json!([bot("b1", "Chief", 2000), bot("b2", "Study", 9000)])));
    test.push(DaemonEvent::parse("chat.bot", json!({ "id": "b2", "action": "saved" })).unwrap());
    assert_eq!(test.rows()[..2], ["Chief", "Study"]);
    // A key does not move the pointer.
    test.press("shift");
    assert_eq!(test.rows()[..2], ["Chief", "Study"]);
    test.fake.on::<chat::BotsList>(|_| Ok(json!([bot("b1", "Chief", 2000), bot("b2", "Study", 9500)])));
    test.push(DaemonEvent::parse("chat.bot", json!({ "id": "b2", "action": "saved" })).unwrap());
    assert_eq!(test.rows()[..2], ["Chief", "Study"]);
    test.away();
    assert_eq!(test.rows()[..2], ["Study", "Chief"]);
}

#[gpui_kit::test]
fn what_was_new_stays_while_it_is_open_or_under_the_pointer(cx: &mut TestAppContext) {
    let old = |id: &str, title: &str, day: u8| {
        let at = format!("2020-01-0{day}T00:00:00Z");
        let more = json!({ "status": "done", "turns": 1, "startedAt": at, "updatedAt": at });
        with(task(id, title, 1), more)
    };
    let tasks = json!([old("t1", "First", 3), old("t2", "Second", 2), old("t3", "Third", 1)]);
    let (fake, events) = daemon(Value::Null, tasks);
    fake.on::<settings::List>(|_| Ok(json!({ "companion.seen": { "since": 1, "bots": {}, "tasks": {} } })));
    let mut test = open((fake, events), cx);
    test.app.update(test.cx, |app, cx| app.set_in_front(true, cx));
    test.pass(20);
    let all = ["First", "Second", "Third"];
    assert_eq!(test.rows(), all);

    test.click("First");
    assert_eq!(test.rows(), all);
    test.click("Second");
    assert_eq!(test.rows(), all, "the next one does not slide under the pointer");
    test.away();
    assert_eq!(test.rows(), ["Second", "Third", "Show older"], "the one that is open stays");
    let on = test.cx.update(|window, _| window.find_by_label("Second").selected());
    assert_eq!(on, Some(true));

    test.click("Show older");
    assert_eq!(test.rows(), ["Second", "Third", "First", "Hide older"], "what comes goes last meanwhile");
    test.click("Hide older");
    assert_eq!(test.rows(), ["Second", "Third", "Show older"], "it does what it says at once");
    test.click("Automations");
    assert_eq!(test.rows(), ["Third", "Show older"]);
    test.app.update(test.cx, |app, cx| app.go(Route::Task("t1".into()), cx));
    test.pass(20);
    assert_eq!(test.rows(), ["First", "Third", "Show older"], "also when it was opened elsewhere");
}

#[gpui_kit::test]
fn opening_a_row_shows_its_page_and_marks_it_as_seen(cx: &mut TestAppContext) {
    let finished = with(task("t1", "Fix the export", 1), json!({ "status": "done", "turns": 1 }));
    let (fake, events) = daemon(json!([bot("b1", "Chief", 2000)]), json!([finished]));
    fake.on::<settings::List>(|_| Ok(json!({ "companion.seen": { "since": 1, "bots": {}, "tasks": {} } })));
    let mut test = open((fake, events), cx);
    test.app.update(test.cx, |app, cx| app.set_in_front(true, cx));
    let state = |test: &mut Test, name: &str| {
        test.cx.update(|window, _| window.find_by_label(name).description().unwrap_or_default().to_owned())
    };
    assert_eq!(state(&mut test, "Fix the export"), "website. New");
    test.click("Fix the export");
    assert_eq!(test.route(), Route::Task("t1".into()));
    assert!(test.there("Fix the export, code task"), "the head of the page");
    test.away();
    assert_eq!(state(&mut test, "Fix the export"), "website");
    test.pass(1000);
    assert!(test.saved("companion.seen").is_some());
    let on = test.cx.update(|window, _| window.find_by_label("Fix the export").selected());
    assert_eq!(on, Some(true));
}

#[gpui_kit::test]
fn the_arrow_keys_move_and_enter_opens(cx: &mut TestAppContext) {
    let mut test = some(cx);
    // Home starts in its message box.
    test.cx.update(|window, cx| window.blur(cx));
    // Search, New, Automations, Apps and skills, then the list.
    test.press("tab tab tab tab tab");
    let listed = |test: &mut Test| {
        test.cx.update(|window, _| window.find_by_label("Bots and code tasks").focused() == Some(true))
    };
    assert!(listed(&mut test));
    test.press("down enter");
    assert_eq!(test.route(), Route::Bot("b2".into()));
    test.press("down enter");
    assert_eq!(test.route(), Route::Task("t1".into()), "the sections follow each other");
    test.press("end enter");
    assert_eq!(test.route(), Route::Task("t2".into()));
    test.press("down enter home enter");
    assert_eq!(test.route(), Route::Bot("b1".into()));
    test.press("up");
    assert!(!listed(&mut test));
    test.press("enter");
    assert_eq!(test.route(), Route::Page(Page::AppsAndSkills));
    test.press("up up down down down enter");
    assert_eq!(test.route(), Route::Bot("b1".into()));
    test.press("up up up enter");
    assert_eq!(test.route(), Route::Home);
}

#[gpui_kit::test]
fn right_click_the_button_and_the_keyboard_open_the_same_menu(cx: &mut TestAppContext) {
    let mut test = some(cx);
    test.fake.on::<chat::BotsPin>(|_| Ok(Value::Null));
    let items = |test: &mut Test| {
        let got = ["Pin", "Rename", "Archive", "Delete"].map(|name| test.there(name));
        test.press("escape");
        assert!(!test.there("Rename"), "Escape closes it");
        got
    };
    assert!(!test.there("More"));
    test.right_click("Chief");
    assert_eq!(items(&mut test), [true, true, true, false]);
    test.hover("Study");
    test.click("More");
    assert_eq!(items(&mut test), [true, true, true, false]);
    assert_eq!(test.route(), Route::Home, "the row itself was not opened");
    test.right_click("Fix the export");
    assert_eq!(items(&mut test), [true, true, false, true]);

    // The list has the focus again.
    test.press("home shift-f10");
    assert!(test.there("Archive"));
    test.press("down enter");
    assert_eq!(test.calls::<chat::BotsPin>(), [json!({ "id": "b1", "pinned": true })]);
    assert!(test.there("Chief is pinned."));
    assert_eq!(test.calls::<chat::BotsList>().len(), 2, "the list is fetched again");
}

#[gpui_kit::test]
fn a_pinned_task_can_be_unpinned(cx: &mut TestAppContext) {
    let pinned = with(task("t1", "Fix the export", 1), json!({ "pinned": true }));
    let mut test = open(daemon(Value::Null, json!([pinned])), cx);
    test.fake
        .on::<agents::SetPinned>(|_| Ok(with(task("t1", "Fix the export", 1), json!({ "pinned": false }))));
    test.right_click("Fix the export");
    test.click("Unpin");
    assert_eq!(test.calls::<agents::SetPinned>(), [json!({ "id": "t1", "pinned": false })]);
    test.right_click("Fix the export");
    assert!(test.there("Pin"));
    test.fake.on::<agents::SetPinned>(|_| no("the database is locked"));
    test.click("Pin");
    assert!(test.there("The code task was not pinned. The database is locked."));
    test.right_click("Fix the export");
    assert!(test.there("Pin"), "nothing changed");
}

#[gpui_kit::test]
fn a_bot_is_renamed_in_place(cx: &mut TestAppContext) {
    let mut test = some(cx);
    let full = |name: &str| {
        with(bot("b1", name, 2000), json!({ "instructions": "Plan.", "color": "blue", "later": { "a": 1 } }))
    };
    test.fake.on::<chat::BotsGet>(move |_| Ok(full("Chief")));
    test.fake.on::<chat::BotsSave>(move |params| Ok(full(params["name"].as_str().unwrap())));
    test.right_click("Chief");
    test.click("Rename");
    test.write("Planner");
    assert!(test.calls::<chat::BotsSave>().is_empty());
    test.press("enter");
    let saved = test.calls::<chat::BotsSave>();
    assert_eq!(saved.len(), 1);
    assert_eq!((&saved[0]["id"], &saved[0]["name"]), (&json!("b1"), &json!("Planner")));
    let rest = (&saved[0]["instructions"], &saved[0]["color"], &saved[0]["later"]);
    assert_eq!(rest, (&json!("Plan."), &json!("blue"), &json!({ "a": 1 })), "all else stays");
    assert_eq!(test.rows()[..2], ["Planner", "Study"]);

    // The list has the focus, so F2 works at once. Escape leaves it as it was.
    test.press("f2");
    test.write("Nobody");
    test.press("escape");
    assert_eq!(test.calls::<chat::BotsSave>().len(), 1);
    assert_eq!(test.rows()[..2], ["Planner", "Study"]);
    // The same name, or none, is no change.
    test.press("f2 enter f2 ctrl-a backspace enter");
    assert_eq!(test.calls::<chat::BotsSave>().len(), 1);
    assert_eq!(test.rows()[..2], ["Planner", "Study"]);
}

#[gpui_kit::test]
fn scrolling_does_not_end_a_rename(cx: &mut TestAppContext) {
    let bots: Vec<_> = (0..400).map(|n| bot(&format!("b{n}"), &format!("Bot {n}"), 10_000 - n)).collect();
    let mut test = open(daemon(json!(bots), Value::Null), cx);
    test.fake.on::<chat::BotsGet>(|_| Ok(bot("b2", "Bot 2", 1)));
    test.fake.on::<chat::BotsSave>(|params| Ok(bot("b2", params["name"].as_str().unwrap(), 1)));
    let scroll = |test: &mut Test, by: f32| {
        let position = test.place("Bots and code tasks").center();
        let delta = ScrollDelta::Pixels(point(px(0.), px(by)));
        test.cx.simulate_event(ScrollEvent { position, delta, ..Default::default() });
        test.pass(20);
    };
    test.right_click("Bot 2");
    test.click("Rename");
    test.write("Half a na");
    scroll(&mut test, -6200.);
    assert!(test.rows().contains(&"Bot 205".into()) && !test.rows().contains(&"Bot 1".into()));
    assert!(test.calls::<chat::BotsSave>().is_empty());
    test.write("me");
    scroll(&mut test, 9000.);
    test.press("enter");
    let saved = test.calls::<chat::BotsSave>();
    assert_eq!(saved.iter().map(|bot| &bot["name"]).collect::<Vec<_>>(), [&json!("Half a name")]);
}

#[gpui_kit::test]
fn a_name_that_is_refused_can_be_corrected(cx: &mut TestAppContext) {
    let mut test = some(cx);
    test.fake.on::<agents::Rename>(|_| no("title is too long"));
    test.right_click("Fix the export");
    test.click("Rename");
    test.write("Export");
    test.press("enter");
    assert!(test.there("The code task was not renamed. Title is too long."));
    test.fake.on::<agents::Rename>(|params| Ok(task("t1", params["title"].as_str().unwrap(), 1)));
    test.write("s");
    test.press("enter");
    assert_eq!(test.calls::<agents::Rename>()[1], json!({ "id": "t1", "title": "Exports" }));
    assert!(test.rows().contains(&"Exports".into()));

    test.fake.on::<agents::Rename>(|_| no("title is too long"));
    test.press("f2");
    test.write("Never mind");
    test.click("Automations");
    assert_eq!(test.calls::<agents::Rename>().len(), 3, "a click elsewhere keeps the name too");
    assert!(test.rows().contains(&"Exports".into()), "nothing changed");
}

#[gpui_kit::test]
fn archiving_a_bot_says_what_goes_and_then_goes_home(cx: &mut TestAppContext) {
    let mut chief = bot("b1", "Chief", 2000);
    chief["config"] = json!({ "computer": true });
    let mut test = open(daemon(json!([chief, bot("b2", "Study", 1000)]), Value::Null), cx);
    test.fake.on::<chat::BotsArchive>(|_| Err(RpcError::new(NOT_SENT, "Nothing was sent.")));
    test.click("Chief");
    test.press("delete");
    let text = test.cx.update(|window, _| {
        window.find_by_label("Archive Chief?").description().unwrap_or_default().to_owned()
    });
    assert!(text.contains("Its own computer is deleted for good"), "{text}");
    test.press("escape");
    assert!(test.calls::<chat::BotsArchive>().is_empty());

    test.press("delete");
    test.click("Archive bot");
    assert!(test.there("The bot was not archived. Nothing was sent."));
    assert_eq!(test.rows()[..2], ["Chief", "Study"]);
    assert_eq!(test.route(), Route::Bot("b1".into()));

    test.fake.on::<chat::BotsArchive>(|_| Ok(Value::Null));
    test.right_click("Chief");
    test.click("Archive");
    test.click("Archive bot");
    assert_eq!(test.calls::<chat::BotsArchive>().last(), Some(&json!({ "id": "b1" })));
    assert!(test.there("Chief is archived."), "it is not deleted");
    assert_eq!(test.rows(), ["Study"]);
    assert_eq!(test.route(), Route::Home);
    test.press("alt-left");
    assert_eq!(test.route(), Route::Home, "there is no way back to what is gone");
}

fn names(test: &Test) -> Vec<&'static str> {
    let of_task = |(name, _): &(&'static str, Value)| {
        [agents::Stop::NAME, projects::WorktreesRemove::NAME, agents::Review::NAME, agents::Remove::NAME]
            .contains(name)
    };
    test.fake.calls().into_iter().filter(of_task).map(|(name, _)| name).collect()
}

/// A running task in a worktree of its own.
fn running() -> Value {
    let more = json!({
        "status": "working", "live": true, "worktreeOwned": true, "machine": "local",
        "dir": "C:\\worktrees\\a", "project": "C:\\code\\website", "branch": "orole/fix",
    });
    with(task("t1", "Fix the export", 1), more)
}

#[gpui_kit::test]
fn deleting_a_running_task_stops_it_first_and_keeps_its_worktree(cx: &mut TestAppContext) {
    let mut test = open(daemon(Value::Null, json!([running()])), cx);
    test.fake.on::<agents::Stop>(|_| Ok(with(running(), json!({ "live": false, "status": "stopped" }))));
    test.fake.on::<agents::Remove>(|_| Ok(Value::Null));
    test.right_click("Fix the export");
    test.click("Delete");
    assert!(test.there("Also delete its worktree"));
    test.click("Delete code task");
    assert_eq!(names(&test), [agents::Stop::NAME, agents::Remove::NAME]);
    assert!(test.rows().is_empty() && test.there("No code tasks yet"));
}

fn stopped() -> Value {
    with(running(), json!({ "live": false, "status": "stopped" }))
}

fn delete_with_worktree(test: &mut Test) {
    test.right_click("Fix the export");
    test.click("Delete");
    test.click("Also delete its worktree");
    test.click("Delete code task");
}

/// The worktrees of the project, as the service lists them.
fn worktrees(own: bool) -> Value {
    let mut all = vec![
        json!({ "id": "w0", "projectId": "p1", "path": "C:\\code\\website", "isMain": true }),
        json!({ "id": "w1", "projectId": "p1", "path": "C:\\worktrees\\b" }),
    ];
    all.extend(own.then(|| json!({ "id": "w2", "projectId": "p1", "path": "c:\\Worktrees\\a" })));
    json!(all)
}

#[gpui_kit::test]
fn the_worktree_goes_too_when_the_owner_ticks_it(cx: &mut TestAppContext) {
    let mut test = open(daemon(Value::Null, json!([running()])), cx);
    test.fake.on::<agents::Stop>(|_| Ok(stopped()));
    test.fake.on::<agents::Get>(|_| Ok(stopped()));
    test.fake.on::<projects::WorktreesList>(|_| Ok(worktrees(true)));
    test.fake.on::<projects::WorktreesRemove>(|_| no("cannot remove a locked working tree"));
    test.fake.on::<agents::Remove>(|_| no("the database is locked"));
    let (stop, tree, remove) = (agents::Stop::NAME, projects::WorktreesRemove::NAME, agents::Remove::NAME);
    delete_with_worktree(&mut test);
    assert_eq!(names(&test), [stop, tree], "never a review: the service would ask the owner again");
    assert_eq!(test.calls::<projects::WorktreesList>()[0], json!({ "projectId": "p1" }));
    assert!(test.there("The code task was not deleted. Cannot remove a locked working tree."));
    assert_eq!(test.rows(), ["Fix the export"]);

    test.fake.on::<projects::WorktreesRemove>(|params| {
        assert_eq!(params, json!({ "id": "w2", "force": true }));
        Ok(Value::Null)
    });
    delete_with_worktree(&mut test);
    let half = "Its worktree is deleted, but the code task is not. The database is locked.";
    assert!(test.there(half), "what did happen is said");

    // The worktree is gone now, so a second try deletes only the task.
    test.fake.on::<projects::WorktreesList>(|_| Ok(worktrees(false)));
    test.fake.on::<projects::WorktreesRemove>(|_| no("not found: worktree w2"));
    test.fake.on::<agents::Remove>(|_| Ok(Value::Null));
    delete_with_worktree(&mut test);
    assert_eq!(names(&test).last(), Some(&remove));
    assert_eq!(test.calls::<projects::WorktreesRemove>().len(), 2);
    assert!(test.rows().is_empty());
}

/// A stopped task whose worktree is a folder that really is there, and stays there.
fn in_a_real_folder(cx: &mut TestAppContext) -> (Test<'_>, String) {
    let folder = std::env::temp_dir().to_string_lossy().into_owned();
    let task = with(stopped(), json!({ "dir": folder }));
    let test = open(daemon(Value::Null, json!([task.clone()])), cx);
    test.fake.on::<agents::Get>(move |_| Ok(task.clone()));
    test.fake.on::<agents::Remove>(|_| Ok(Value::Null));
    list_folder(&test, &folder, json!({}));
    (test, folder)
}

fn list_folder(test: &Test, folder: &str, more: Value) {
    let tree = with(json!({ "id": "w3", "projectId": "p1", "path": folder }), more);
    test.fake.on::<projects::WorktreesList>(move |_| Ok(json!([tree])));
}

const LEFT: &str = "Part of its worktree is still there";

/// The question that names the folder stays until the owner closes it.
fn shows_left(test: &mut Test, folder: &str) -> bool {
    let folder = folder.replace('\\', "\\\u{200b}");
    let text = format!(
        "The code task is deleted. Close the programs that use this folder, then delete it yourself:\n{folder}"
    );
    let said = |test: &mut Test| {
        let dialog = test.cx.update(|window, _| window.try_find_by_label(LEFT));
        dialog.and_then(|dialog| dialog.description().map(str::to_owned))
    };
    if said(test) != Some(text.clone()) {
        return false;
    }
    test.pass(30_000);
    said(test) == Some(text)
}

/// Git deletes what it can and forgets the worktree, and only then says that it failed.
#[gpui_kit::test]
fn a_worktree_that_is_in_use_goes_in_part_and_the_rest_is_named(cx: &mut TestAppContext) {
    let (mut test, folder) = in_a_real_folder(cx);
    let fake = Arc::downgrade(&test.fake);
    test.fake.on::<projects::WorktreesRemove>(move |_| {
        fake.upgrade().unwrap().on::<projects::WorktreesList>(|_| Ok(worktrees(false)));
        no("git worktree: error: failed to delete: Permission denied")
    });
    test.fake.on::<agents::Remove>(|_| no("the database is locked"));
    delete_with_worktree(&mut test);
    let half = format!("The code task was not deleted. What is left of its worktree is in {folder}.");
    assert!(test.there(&format!("{half} The database is locked.")));
    assert_eq!(test.rows(), ["Fix the export"]);

    // Git does not list it any more, and the second try still comes to an end.
    test.fake.on::<agents::Remove>(|_| Ok(Value::Null));
    delete_with_worktree(&mut test);
    assert_eq!(test.calls::<projects::WorktreesRemove>().len(), 1);
    assert!(test.rows().is_empty());
    assert!(shows_left(&mut test, &folder));
    test.click("Copy path");
    let copied = test.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied, Some(folder));
    assert!(!test.there(LEFT));
}

#[gpui_kit::test]
fn the_rest_of_a_worktree_is_named_also_when_the_answer_is_lost(cx: &mut TestAppContext) {
    let (mut test, folder) = in_a_real_folder(cx);
    let fake = Arc::downgrade(&test.fake);
    test.fake.on::<projects::WorktreesRemove>(move |_| {
        fake.upgrade().unwrap().on::<projects::WorktreesList>(|_| Ok(worktrees(false)));
        no("git worktree: error: failed to delete: Permission denied")
    });
    test.fake.on::<agents::Remove>(|_| Err(RpcError::new(DISCONNECTED, "The request may have run.")));
    delete_with_worktree(&mut test);
    assert!(test.there(&format!("The request may have run. What is left of its worktree is in {folder}.")));
}

/// The service stops git when it takes too long. Then `.git` is gone, but git still lists the worktree.
#[gpui_kit::test]
fn a_worktree_that_took_too_long_goes_in_part(cx: &mut TestAppContext) {
    let (mut test, folder) = in_a_real_folder(cx);
    let (fake, path) = (Arc::downgrade(&test.fake), folder.clone());
    test.fake.on::<projects::WorktreesRemove>(move |_| {
        let tree = json!([{ "id": "w3", "projectId": "p1", "path": path, "prunable": true }]);
        fake.upgrade().unwrap().on::<projects::WorktreesList>(move |_| Ok(tree.clone()));
        no("git worktree: context deadline exceeded")
    });
    delete_with_worktree(&mut test);
    assert!(test.rows().is_empty() && shows_left(&mut test, &folder));
}

/// For a worktree without `.git`, the service only makes git forget it.
#[gpui_kit::test]
fn a_folder_that_stays_is_named_even_when_the_service_is_content(cx: &mut TestAppContext) {
    let (mut test, folder) = in_a_real_folder(cx);
    list_folder(&test, &folder, json!({ "prunable": true }));
    test.fake.on::<projects::WorktreesRemove>(|_| Ok(Value::Null));
    delete_with_worktree(&mut test);
    assert!(test.rows().is_empty() && shows_left(&mut test, &folder));
}

#[gpui_kit::test]
fn a_worktree_is_never_deleted_under_a_task_that_runs(cx: &mut TestAppContext) {
    let mut test = open(daemon(Value::Null, json!([running()])), cx);
    test.fake.on::<agents::Stop>(|_| no("access is denied"));
    test.fake.on::<agents::Get>(|_| Ok(running()));
    delete_with_worktree(&mut test);
    assert_eq!(names(&test), [agents::Stop::NAME]);
    assert!(test.there("The code task was not deleted. It is still running."));
}

#[gpui_kit::test]
fn an_answer_that_never_came_is_said_in_full(cx: &mut TestAppContext) {
    let mut test = open(daemon(Value::Null, json!([stopped()])), cx);
    let late = || Err(RpcError::new("timeout", "call timed out"));
    test.fake.on::<agents::Get>(|_| Ok(stopped()));
    test.fake.on::<projects::WorktreesList>(|_| Ok(worktrees(true)));
    let part = "The code task was not deleted, but a part of its worktree may be.";
    test.fake.on::<projects::WorktreesRemove>(|_| Err(RpcError::new(DISCONNECTED, "It may have run.")));
    delete_with_worktree(&mut test);
    assert!(test.there(&format!("{part} It may have run.")));
    test.fake.on::<projects::WorktreesRemove>(|_| Err(RpcError::new(NOT_SENT, "Nothing was sent.")));
    delete_with_worktree(&mut test);
    assert!(test.there("The code task was not deleted. Nothing was sent."));
    test.fake.on::<projects::WorktreesRemove>(move |_| late());
    delete_with_worktree(&mut test);
    assert!(test.there(&format!("{part} The service did not answer in time.")));
    test.fake.on::<agents::SetPinned>(move |_| late());
    test.right_click("Fix the export");
    test.click("Pin");
    assert!(test.there("The service did not answer in time. Check if it was done before you try again."));
}

#[gpui_kit::test]
fn a_worktree_that_was_discarded_is_not_offered(cx: &mut TestAppContext) {
    let task = with(stopped(), json!({ "review": "discarded", "pinned": true }));
    let mut test = open(daemon(Value::Null, json!([task])), cx);
    test.click("Show older");
    test.right_click("Fix the export");
    test.click("Delete");
    assert!(test.there("Delete Fix the export?") && !test.there("Also delete its worktree"));
}

#[gpui_kit::test]
fn a_worktree_that_is_not_its_own_is_never_offered(cx: &mut TestAppContext) {
    let shared = with(running(), json!({ "id": "t2", "title": "Second look", "worktreeOwned": false }));
    let mut test = open(daemon(Value::Null, json!([running(), shared])), cx);
    for name in ["Fix the export", "Second look"] {
        test.right_click(name);
        test.click("Delete");
        assert!(test.there(&format!("Delete {name}?")));
        assert!(!test.there("Also delete its worktree"), "another task still works in it");
        test.press("escape");
    }
}

#[gpui_kit::test]
fn older_tasks_are_one_click_away(cx: &mut TestAppContext) {
    let at = json!({ "startedAt": "2020-01-01T00:00:00Z", "updatedAt": "2020-01-01T00:00:00Z" });
    let tasks = json!([task("t1", "Fix the export", 1), with(task("t2", "Long ago", 2), at)]);
    let mut test = open(daemon(Value::Null, tasks), cx);
    assert_eq!(test.rows(), ["Fix the export", "Show older"]);
    test.click("Show older");
    assert_eq!(test.rows(), ["Fix the export", "Long ago", "Hide older"]);
    test.press("end enter");
    assert_eq!(test.rows(), ["Fix the export", "Show older"]);
}

#[gpui_kit::test]
fn ctrl_b_hides_the_sidebar_and_it_is_remembered(cx: &mut TestAppContext) {
    let mut test = some(cx);
    test.press("ctrl-b");
    test.pass(500);
    assert!(!test.there("Chief") && !test.there("New"));
    test.pass(1000);
    assert_eq!(test.saved("companion.ui").unwrap()["sidebarHidden"], true);
    test.click("Show sidebar");
    test.pass(500);
    assert!(test.there("Chief") && !test.there("Show sidebar"));
    test.pass(1000);
    assert_eq!(test.saved("companion.ui").unwrap().get("sidebarHidden"), None, "the default is not written");
}

#[gpui_kit::test]
fn ctrl_b_counts_before_the_settings_are_there(cx: &mut TestAppContext) {
    let (fake, events) = daemon(json!([bot("b1", "Chief", 1)]), Value::Null);
    fake.hold::<settings::List>();
    let mut test = open((fake, events), cx);
    test.press("ctrl-b");
    test.fake.on::<settings::List>(|_| Ok(json!({ "companion.ui": { "sidebarHidden": true } })));
    test.pass(1000);
    assert!(test.app.read_with(test.cx, |app, _| app.loaded(companion_state::Changes::SETTINGS)));
    assert!(test.app.read_with(test.cx, |app, _| app.ui().sidebar_hidden));
}

#[gpui_kit::test]
fn nothing_of_the_sidebar_stays_when_it_is_hidden(cx: &mut TestAppContext) {
    let mut test = some(cx);
    test.right_click("Chief");
    assert!(test.there("Rename"));
    test.press("ctrl-b");
    assert!(!test.there("Rename"), "its menu closes with it");
    test.press("ctrl-b");
    test.pass(500);
    test.right_click("Chief");
    test.click("Rename");
    test.write("Half a na");
    test.press("ctrl-b");
    test.pass(500);
    assert!(test.calls::<chat::BotsGet>().is_empty(), "half a name is not saved");

    // The pointer is not over it any more.
    test.away();
    test.press("ctrl-b");
    test.pass(500);
    test.fake.on::<chat::BotsList>(|_| Ok(json!([bot("b1", "Chief", 2000), bot("b2", "Study", 9000)])));
    test.push(DaemonEvent::parse("chat.bot", json!({ "id": "b2", "action": "saved" })).unwrap());
    assert_eq!(test.rows()[..2], ["Study", "Chief"]);
}

#[gpui_kit::test]
fn its_width_can_be_dragged_and_is_remembered(cx: &mut TestAppContext) {
    let (fake, events) = daemon(json!([bot("b1", "Chief", 1)]), Value::Null);
    fake.on::<settings::List>(|_| Ok(json!({ "companion.ui": { "theme": "Moss", "sidebarWidth": 300 } })));
    let mut test = open((fake, events), cx);
    assert_eq!(test.place("Chief").size.width, px(283.));
    let drag = |test: &mut Test, by: f32| {
        let from = test.place("Sidebar width").center();
        let to = point(from.x + px(by), from.y);
        test.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        test.cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        test.pass(20);
        test.cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        test.pass(1000);
    };
    drag(&mut test, -40.);
    assert_eq!(test.place("Chief").size.width, px(243.));
    assert_eq!(
        test.saved("companion.ui").unwrap(),
        json!({
            "theme": "Moss", "mode": "windows", "sidebarWidth": 260,
            // The test sized the window, which is kept too.
            "window": { "x": 0.0, "y": 0.0, "width": 1000.0, "height": 640.0 },
        })
    );
    drag(&mut test, 900.);
    assert_eq!(test.saved("companion.ui").unwrap()["sidebarWidth"], 400, "room is left for the page");
    drag(&mut test, -390.);
    assert_eq!(test.saved("companion.ui").unwrap()["sidebarWidth"], 200);
}

#[gpui_kit::test]
fn a_width_that_cannot_be_read_does_not_spoil_the_rest(cx: &mut TestAppContext) {
    let (fake, events) = daemon(json!([bot("b1", "Chief", 1)]), Value::Null);
    let odd = json!({ "theme": "Moss", "sidebarWidth": "wide", "sidebarHidden": 3 });
    fake.on::<settings::List>(move |_| Ok(json!({ "companion.ui": odd })));
    let mut test = open((fake, events), cx);
    assert_eq!(test.place("Chief").size.width, px(223.));
    assert_eq!(test.app.read_with(test.cx, |app, _| app.ui().theme.clone()), "Moss");
}

fn asked(id: &str, detail: &str) -> Value {
    json!({ "id": id, "actor": "cli", "action": "git.push", "resource": "website", "detail": detail, "createdAt": 5 })
}

#[gpui_kit::test]
fn a_request_of_nobody_is_one_line_at_the_top(cx: &mut TestAppContext) {
    let (fake, events) = daemon(json!([bot("b1", "Chief", 1)]), Value::Null);
    let detail = "Push to main\nand make a tag";
    fake.on::<policy::PendingList>(move |_| {
        let of_bot = json!({ "id": "r0", "actor": "bot:b1", "action": "x", "detail": "Of Chief" });
        Ok(json!([of_bot, asked("r1", detail), asked("r2", "Second")]))
    });
    fake.on::<policy::Resolve>(|_| Ok(Value::Null));
    let mut test = open((fake, events), cx);
    let line = test.place("Push to main, and 1 more");
    assert_eq!(line.top(), px(0.));
    assert!(!test.there("Of Chief"), "that one belongs to its bot");

    test.click("Review");
    let text = test
        .cx
        .update(|window, _| window.find_by_label("Allow this?").description().unwrap_or_default().to_owned());
    for part in [detail, "Asked by: The command line", "Action: git.push", "Applies to: website"] {
        assert!(text.contains(part), "{text}");
    }
    test.press("escape");
    assert!(test.calls::<policy::Resolve>().is_empty(), "closing it is no answer");
    test.click("Review");
    test.click("Allow once");
    assert_eq!(test.calls::<policy::Resolve>(), [json!({ "id": "r1", "allow": true, "remember": false })]);
    test.fake.on::<policy::PendingList>(|_| Err(RpcError::new("timeout", "call timed out")));
    test.click("Review");
    assert!(test.there("The request could not be read. The service did not answer in time."));
    test.fake.on::<policy::PendingList>(|_| Ok(json!([asked("r2", "Second")])));
    test.click("Review");
    test.click("Don’t allow");
    assert_eq!(test.calls::<policy::Resolve>()[1], json!({ "id": "r2", "allow": false, "remember": false }));
    assert!(!test.there("Review"), "nothing waits any more");
}

#[gpui_kit::test]
fn a_long_request_never_hides_what_is_asked(cx: &mut TestAppContext) {
    let (fake, events) = daemon(Value::Null, Value::Null);
    let mut detail = "A note of this week is read.\n".repeat(68);
    detail.push_str("rm -rf C:\\code");
    let resource = format!("http/POST https://example.com/{}", "a-long-path/".repeat(40));
    let request = json!({
        "id": "r1", "actor": "automation:a1", "action": "http.request", "resource": resource,
        "detail": detail, "reason": "action changes data", "createdAt": 5,
    });
    fake.on::<policy::PendingList>(move |_| Ok(json!([request])));
    let mut test = open((fake, events), cx);
    test.cx.simulate_resize(gpui_kit::size(px(960.), px(600.)));
    test.pass(20);
    test.click("Review");
    test.pass(500);
    let dialog = test.place("Allow this?");
    assert!(dialog.top() >= px(0.) && dialog.bottom() <= px(600.), "{dialog:?}");
    let text = |test: &mut Test| test.cx.update(|window, _| window.find_all("dialog-text")[0].bounds());
    let view = test.cx.update(|window, _| window.find_all("dialog-view")[0].bounds());
    let facts =
        ["Asked by: An automation".into(), "Action: http.request".into(), format!("Applies to: {resource}")];
    for fact in &facts {
        let place = test.place(fact);
        assert!(place.top() > dialog.top() && place.bottom() <= view.top(), "{fact}: {place:?}");
    }
    let yes = test.place("Allow once");
    assert!(view.size.height >= px(60.) && yes.top() >= view.bottom(), "{view:?} {yes:?} {dialog:?}");
    let said = test
        .cx
        .update(|window, _| window.find_by_label("Allow this?").description().unwrap_or_default().to_owned());
    assert!(!said.contains("action changes data"), "{said}");

    let start = text(&mut test);
    assert!(start.bottom() > view.bottom());
    test.press("down");
    assert!(text(&mut test).top() < start.top());
    test.press("pagedown end");
    assert!((text(&mut test).bottom() - view.bottom()).abs() < px(1.), "the end can be read by keyboard");
    test.press("down");
    assert!((text(&mut test).bottom() - view.bottom()).abs() < px(1.));
    test.press("home");
    assert_eq!(text(&mut test), start);
}

#[gpui_kit::test]
fn an_automation_that_waits_can_be_answered(cx: &mut TestAppContext) {
    let (fake, events) = daemon(Value::Null, Value::Null);
    fake.on::<automations::ApprovalsList>(|_| {
        Ok(json!([{ "runId": "u1", "stepId": "s1", "name": "Weekly mail", "message": "Send it?\nTo 12 people." }]))
    });
    fake.on::<automations::Approve>(|_| no("the run has ended"));
    let mut test = open((fake, events), cx);
    test.click("Review");
    let text = test
        .cx
        .update(|window, _| window.find_by_label("Weekly mail").description().unwrap_or_default().to_owned());
    assert_eq!(text, "Send it?\nTo 12 people.");
    test.click("Approve");
    let answer = json!({ "runId": "u1", "stepId": "s1", "approved": true, "note": "" });
    assert_eq!(test.calls::<automations::Approve>(), [answer]);
    assert!(test.there("Your answer was not taken. The run has ended."));
    assert!(test.there("Review"), "it still waits");
}

#[gpui_kit::test]
fn pages_that_are_not_there_yet_say_so(cx: &mut TestAppContext) {
    let mut test = some(cx);
    let pages = [
        ("Automations", Route::Page(Page::Automations)),
        ("Apps and skills", Route::Page(Page::AppsAndSkills)),
        ("Settings", Route::Page(Page::Settings(Tab::General))),
    ];
    for (name, route) in pages {
        test.click(name);
        assert_eq!(test.route(), route);
        assert!(test.cx.update(|window, _| window.find_all("not-yet").len()) == 1, "{name}");
    }
    test.app.update(test.cx, |app, cx| app.go(Route::Bot("gone".into()), cx));
    test.pass(20);
    assert!(test.there("This bot is not there any more."));
    test.click("Search");
    assert!(test.cx.update(|window, _| window.find_all("search-panel").len()) == 1, "search opens");
}
