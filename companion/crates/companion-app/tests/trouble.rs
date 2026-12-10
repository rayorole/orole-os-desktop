//! The line at the top when the service is gone or older, and what the window does on Close.

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use companion_app::{
    app::App,
    platform::{Desktop, set_desktop},
    shell::{self, Shell},
    ui,
    window_state::Place,
};
use companion_client::{ClientEvent, Fake, LinkState};
use companion_protocol::{Method, agents, automations, chat, daemon, policy, projects, sandbox, settings};
use gpui_kit::{
    AppContext, Bounds, Entity, Modifiers, TestAppContext, VisualTestContext, Window, WindowBounds, base,
    point, px, size,
    test::{TestQueryExt, TestWindowExt},
};
use serde_json::{Value, json};

type Service = (Arc<Fake>, async_channel::Receiver<ClientEvent>);

/// Remembers what was asked of Windows, and does none of it.
#[derive(Default)]
struct Seen {
    tray: bool,
    asked: RefCell<Vec<&'static str>>,
}

impl Desktop for Seen {
    fn open_logs(&self) {
        self.asked.borrow_mut().push("open logs");
    }
    fn tray_shown(&self) -> bool {
        self.tray
    }
    fn hide(&self, _: &Window) {
        self.asked.borrow_mut().push("hide");
    }
    fn minimise(&self, _: &Window) {
        self.asked.borrow_mut().push("minimise");
    }
    fn show(&self, _: &Window) {
        self.asked.borrow_mut().push("show");
    }
    fn quit(&self, _: &gpui_kit::App) {
        self.asked.borrow_mut().push("quit");
    }
}

fn daemon(ui: Value) -> Service {
    let (fake, events) = Fake::start();
    let bots = json!([
        { "id": "b1", "name": "Chief", "config": { "computer": true }, "lastMessage": { "role": "user", "text": "Hi", "at": 2000 } },
        { "id": "b2", "name": "Study", "config": {}, "lastMessage": { "role": "user", "text": "Hi", "at": 1000 } },
    ]);
    fake.on::<chat::BotsList>(move |_| Ok(bots.clone()));
    let at = "2099-01-01T00:00:00Z";
    let tasks = json!([
        { "id": "t1", "title": "Faster uploads", "projectId": "p1", "status": "working", "live": true, "startedAt": at, "updatedAt": at },
        { "id": "t2", "title": "Old fonts", "projectId": "p1", "status": "stopped", "startedAt": at, "updatedAt": at },
    ]);
    fake.on::<agents::List>(move |_| Ok(tasks.clone()));
    fake.on::<projects::List>(|_| {
        Ok(json!([{ "id": "p1", "name": "website", "path": "C:\\code\\website" }]))
    });
    fake.on::<policy::PendingList>(|_| Ok(Value::Null));
    fake.on::<automations::ApprovalsList>(|_| Ok(Value::Null));
    fake.on::<sandbox::HandoffGet>(|params| Ok(json!({ "botId": params["botId"], "pending": false })));
    fake.on::<sandbox::StatusGet>(|params| {
        Ok(json!({ "botId": params["botId"], "state": "running", "takenOver": false }))
    });
    fake.on::<daemon::HealthGet>(|_| {
        Ok(json!({
            "version": "0.1.0", "pid": 7, "startedAt": "2026-01-01T00:00:00Z", "uptimeSec": 5, "dbVersion": 1,
            "platform": "windows", "goVersion": "go", "goroutines": 1, "memAllocMB": 1.0, "terminals": 2,
            "protocolVersion": 1,
        }))
    });
    fake.on::<settings::List>(move |_| Ok(json!({ "companion.ui": ui })));
    fake.on::<settings::Set>(|_| Ok(Value::Null));
    fake.on::<chat::Send>(|_| Ok(json!({})));
    (fake, events)
}

struct Test<'a> {
    fake: Arc<Fake>,
    app: Entity<App>,
    seen: Rc<Seen>,
    cx: &'a mut VisualTestContext,
}

fn open((fake, events): Service, tray: bool, cx: &mut TestAppContext) -> Test<'_> {
    let daemon = fake.clone();
    let seen = Rc::new(Seen { tray, ..Default::default() });
    let desktop = seen.clone();
    let app = cx.update(|cx| {
        gpui_kit::init(cx);
        ui::init(cx);
        shell::init(cx);
        set_desktop(desktop, cx);
        App::install(daemon, events, cx)
    });
    let shown = app.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let shell = cx.new(|cx| Shell::new(shown, window, cx));
        base::Root::new(shell, window, cx)
    });
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(size(px(1100.), px(760.)));
    let mut test = Test { fake, app, seen, cx };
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

    fn press(&mut self, key: &str) {
        self.cx.update(|window, cx| window.press(key, cx));
        self.pass(20);
    }

    fn write(&mut self, text: &str) {
        self.cx.update(|window, cx| window.input(text, cx));
        self.pass(20);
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

    fn calls<M: Method>(&self) -> Vec<Value> {
        self.fake.calls().into_iter().filter(|(name, _)| *name == M::NAME).map(|(_, params)| params).collect()
    }

    fn link(&mut self, link: LinkState) {
        self.fake.push(ClientEvent::Link(link));
        self.pass(50);
    }

    /// How many lines there are at the top.
    fn lines(&mut self) -> usize {
        self.cx.update(|window, _| window.find_all("trouble").len())
    }

    fn asked(&self) -> Vec<&'static str> {
        self.seen.asked.borrow().clone()
    }
}

#[gpui_kit::test]
fn restarting_and_stopped_keep_what_was_typed(cx: &mut TestAppContext) {
    let mut test = open(daemon(json!({})), true, cx);
    assert_eq!(test.lines(), 0);
    test.write("Half a tho");
    test.link(LinkState::Restarting { attempt: 1 });
    assert_eq!(test.lines(), 0, "not for a moment only");
    test.pass(400);
    assert_eq!(test.lines(), 1);
    test.sees("The service stopped. Starting it again (1 of 3).");
    test.link(LinkState::Stopped { reason: "The service stopped 3 times within a minute.".into() });
    assert_eq!(test.lines(), 1);
    test.sees("The service stopped 3 times within a minute.");
    test.click("Open logs");
    assert_eq!(test.asked(), ["open logs"]);
    test.click("Try again");
    assert_eq!(test.fake.restarts(), 1);

    let before = test.calls::<chat::BotsList>().len();
    test.link(LinkState::Ready { version: "fake".into(), pid: 2 });
    assert_eq!(test.lines(), 0);
    assert!(test.calls::<chat::BotsList>().len() > before, "what is on screen is fetched again");
    test.click("What do you need?");
    test.write("ught");
    test.press("enter");
    test.pass(400);
    assert_eq!(test.calls::<chat::Send>()[0]["text"], "Half a thought");
}

#[gpui_kit::test]
fn a_quick_restart_shows_no_line(cx: &mut TestAppContext) {
    let mut test = open(daemon(json!({})), true, cx);
    test.link(LinkState::Ready { version: companion_app::app::SERVICE_VERSION.into(), pid: 2 });
    test.link(LinkState::Connecting);
    test.link(LinkState::Restarting { attempt: 1 });
    test.pass(200);
    assert_eq!(test.lines(), 0);
    test.link(LinkState::Ready { version: companion_app::app::SERVICE_VERSION.into(), pid: 3 });
    test.pass(1000);
    assert_eq!(test.lines(), 0, "and none after it is back");

    test.link(LinkState::Connecting);
    test.pass(400);
    test.sees("Connecting to the service again.");
}

#[gpui_kit::test]
fn an_older_service_is_restarted_only_on_a_yes(cx: &mut TestAppContext) {
    let mut test = open(daemon(json!({})), true, cx);
    test.link(LinkState::Ready { version: "0.0.1".into(), pid: 3 });
    test.sees("Restart the service?");
    test.sees("Code tasks: Faster uploads");
    test.sees("Computers: Chief");
    test.sees("Terminals: 2 open");
    test.click("Not now");
    assert_eq!(test.fake.restarts(), 0);
    test.sees("The service is older than this app. Some things wait for a restart.");

    test.click("Restart");
    test.sees("Restart the service?");
    test.click("Restart service");
    assert_eq!(test.fake.restarts(), 1);
}

#[gpui_kit::test]
fn a_service_of_the_same_version_asks_nothing(cx: &mut TestAppContext) {
    let mut test = open(daemon(json!({})), true, cx);
    test.link(LinkState::Ready { version: companion_app::app::SERVICE_VERSION.into(), pid: 3 });
    assert!(!test.there("Restart the service?"));
    assert_eq!(test.lines(), 0);
}

#[gpui_kit::test]
fn close_hides_the_window_to_the_tray(cx: &mut TestAppContext) {
    let test = open(daemon(json!({})), true, cx);
    assert!(!test.cx.simulate_close(), "the window stays");
    assert_eq!(test.asked(), ["hide"]);
}

#[gpui_kit::test]
fn without_the_tray_close_minimises(cx: &mut TestAppContext) {
    let test = open(daemon(json!({})), false, cx);
    assert!(!test.cx.simulate_close());
    assert_eq!(test.asked(), ["minimise"]);
}

#[gpui_kit::test]
fn without_the_tray_search_can_quit(cx: &mut TestAppContext) {
    let (fake, events) = daemon(json!({}));
    fake.on::<chat::MessagesSearch>(|_| Ok(json!([])));
    fake.on::<chat::BotsArchived>(|_| Ok(json!([])));
    let mut test = open((fake, events), false, cx);
    test.press("ctrl-k");
    test.write("quit");
    test.pass(400);
    test.sees("Quit Companion");
    test.press("enter");
    assert_eq!(test.asked(), ["quit"]);
}

#[gpui_kit::test]
fn close_keeps_the_place_of_the_window(cx: &mut TestAppContext) {
    let mut test = open(daemon(json!({})), true, cx);
    test.cx.simulate_close();
    test.pass(1000);
    let kept = test.app.read_with(test.cx, |app, _| app.ui().window);
    assert!(kept.is_some_and(|place| place.width == 1100. && place.height == 760.), "{kept:?}");
    let saved = test.calls::<settings::Set>();
    assert!(saved.iter().any(|set| set["value"]["window"]["width"] == 1100.), "{saved:?}");
}

#[gpui_kit::test]
fn a_place_on_a_screen_that_is_gone_is_not_used(cx: &mut TestAppContext) {
    let on_second = json!({ "window": { "x": 2400., "y": 200., "width": 1200., "height": 760. } });
    let test = open(daemon(on_second), true, cx);
    let bounds = test.cx.update(|_, cx| shell::bounds(&test.app, cx));
    let WindowBounds::Windowed(bounds) = bounds else { panic!("{bounds:?}") };
    assert_eq!(bounds.size, size(px(1280.), px(800.)), "the first size, in the middle");
    assert!(bounds.origin.x < px(1920.));

    let here = Place { x: 100., y: 80., width: 1200., height: 760., maximized: true };
    test.app.update(test.cx, |app, cx| app.change_ui(move |ui| ui.window = Some(here), cx));
    let bounds = test.cx.update(|_, cx| shell::bounds(&test.app, cx));
    let place = Bounds::new(point(px(100.), px(80.)), size(px(1200.), px(760.)));
    assert_eq!(bounds, WindowBounds::Maximized(place));
}
