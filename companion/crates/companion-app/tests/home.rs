//! Home and New bot, with a daemon that answers as scripted.

use std::{sync::Arc, time::Duration};

use companion_app::{
    app::{Accounts, App, Route, Start},
    shell::{self, Shell},
    ui,
};
use companion_client::{ClientEvent, DISCONNECTED, Fake, NOT_SENT};
use companion_protocol::{
    DaemonEvent, Method, RpcError, agents, automations, chat, llm, policy, projects, sandbox, settings,
};
use gpui_kit::{
    AppContext, Entity, Modifiers, MouseDownEvent, MouseUpEvent, Role, TestAppContext, VisualTestContext,
    base, px,
    test::{TestQueryExt, TestWindowExt},
};
use serde_json::{Value, json};

type Service = (Arc<Fake>, async_channel::Receiver<ClientEvent>);

fn no(code: &str, message: &str) -> Result<Value, RpcError> {
    Err(RpcError::new(code, message))
}

/// Two bots and two projects, the first of each used last. Claude is signed in.
fn daemon() -> Service {
    let (fake, events) = Fake::start();
    let bot = |id, name, at: i64| json!({ "id": id, "name": name, "config": {}, "lastMessage": { "role": "user", "text": "Hi", "at": at } });
    let bots = json!([bot("b1", "Chief", 2000), bot("b2", "Study", 1000)]);
    fake.on::<chat::BotsList>(move |_| Ok(bots.clone()));
    fake.on::<agents::List>(|_| Ok(json!([])));
    fake.on::<projects::List>(|_| {
        Ok(json!([
            { "id": "p1", "name": "website", "path": "C:\\code\\website", "lastOpened": 2 },
            { "id": "p2", "name": "shop", "path": "C:\\code\\shop", "lastOpened": 1 },
        ]))
    });
    fake.on::<policy::PendingList>(|_| Ok(Value::Null));
    fake.on::<automations::ApprovalsList>(|_| Ok(Value::Null));
    fake.on::<sandbox::HandoffGet>(|params| Ok(json!({ "botId": params["botId"], "pending": false })));
    fake.on::<settings::List>(|_| Ok(json!({})));
    fake.on::<settings::Set>(|_| Ok(Value::Null));
    fake.on::<llm::ProvidersList>(|_| {
        Ok(json!([{ "id": "claude", "name": "Claude", "kind": "cli", "connected": true }]))
    });
    let modes = json!([{ "mode": "manual", "available": true }, { "mode": "yolo", "available": true }]);
    fake.on::<agents::Options>(move |_| {
        Ok(json!({ "harnesses": [{
            "id": "claude", "name": "Claude Code", "available": true, "structured": true,
            "modes": ["structured"], "permissionModes": modes,
            "models": [
                { "id": "opus", "name": "Opus", "default": true },
                { "id": "haiku", "name": "Haiku" },
            ],
        }] }))
    });
    fake.on::<chat::Send>(|_| Ok(json!({})));
    fake.on::<agents::Start>(|params| {
        let at = "2099-01-01T00:00:00Z";
        Ok(json!({
            "id": "t1", "title": params["prompt"], "projectId": params["projectId"], "status": "running",
            "startedAt": at, "updatedAt": at,
        }))
    });
    (fake, events)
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
    cx.simulate_resize(gpui_kit::size(px(1000.), px(640.)));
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

    fn route(&mut self) -> Route {
        self.app.read_with(self.cx, |app, _| app.route().clone())
    }

    fn calls<M: Method>(&self) -> Vec<Value> {
        self.fake.calls().into_iter().filter(|(name, _)| *name == M::NAME).map(|(_, params)| params).collect()
    }

    /// Chooses it and goes back to the box.
    fn code_task(&mut self) {
        self.click("Code task");
        self.pass(20);
        self.click("What do you need?");
    }

    fn tell(&mut self, topic: &str, data: Value) {
        let event = DaemonEvent::parse(topic, data).unwrap();
        self.fake.push(ClientEvent::Daemon(event));
        self.pass(100);
    }

    fn pick_folder(&mut self, folder: &'static str) {
        self.cx.simulate_path_prompt_response(move |_| Some(vec![folder.into()]));
        self.pass(50);
    }

    fn send(&mut self, text: &str) {
        self.write(text);
        self.press("enter");
        self.pass(400);
    }
}

#[gpui_kit::test]
fn a_message_goes_to_the_bot_once_and_opens_it(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.sees("Bot: Chief");
    test.write("  Plan my week ");
    test.press("enter enter");
    test.pass(400);
    let sent = test.calls::<chat::Send>();
    assert_eq!(sent.len(), 1);
    assert_eq!((&sent[0]["botId"], &sent[0]["text"]), (&json!("b1"), &json!("Plan my week")));
    assert!(sent[0]["clientNonce"].as_str().is_some_and(|nonce| nonce.len() > 20), "{sent:?}");
    assert_eq!(test.route(), Route::Bot("b1".into()));
    assert!(test.calls::<agents::Start>().is_empty());
}

#[gpui_kit::test]
fn a_second_enter_does_nothing_while_it_is_sent(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.hold::<chat::Send>();
    let mut test = open((fake, events), cx);
    test.write("Hello");
    test.press("enter enter enter");
    test.pass(2000);
    assert_eq!(test.calls::<chat::Send>().len(), 1);
    test.sees("Sending");
    assert_eq!(test.route(), Route::Home);
}

#[gpui_kit::test]
fn the_last_bot_and_project_are_chosen_again(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<settings::List>(|_| Ok(json!({ "companion.ui": { "lastBot": "b2", "lastProject": "p2" } })));
    let mut test = open((fake, events), cx);
    test.sees("Bot: Study");
    test.code_task();
    test.sees("Project: shop");
}

#[gpui_kit::test]
fn the_text_goes_to_the_bot_that_was_there_when_it_was_written(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.write("Secret for Chief");
    let said = json!({ "id": "m9", "botId": "b2", "seq": 9, "role": "assistant", "status": "done", "createdAt": 9000 });
    test.tell("chat.message", said);
    let first = test.app.read_with(test.cx, |app, _| app.store().sidebar(0, false).bots[0].name.clone());
    assert_eq!(first, "Study", "it is the first one in the sidebar now");
    test.sees("Bot: Chief");
    test.press("enter");
    test.pass(400);
    assert_eq!(test.calls::<chat::Send>()[0]["botId"], "b1");
}

#[gpui_kit::test]
fn a_bot_that_is_gone_is_never_replaced_by_itself(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.click("Bot: Chief");
    test.press("down down enter");
    test.write("For Study only");
    test.tell("chat.bot", json!({ "id": "b2", "action": "archived" }));
    let gone = "Study is not there any more. Choose another bot.";
    test.sees(gone);
    test.press("enter");
    test.pass(400);
    test.sees(gone);
    assert!(test.calls::<chat::Send>().is_empty());
    test.click("Choose a bot");
    test.press("down enter");
    assert!(!test.there(gone));
    test.press("enter");
    test.pass(400);
    let sent = test.calls::<chat::Send>();
    assert_eq!((&sent[0]["botId"], &sent[0]["text"]), (&json!("b1"), &json!("For Study only")));
}

#[gpui_kit::test]
fn a_bot_that_nobody_chose_or_wrote_to_makes_room_for_the_next(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.sees("Bot: Chief");
    test.tell("chat.bot", json!({ "id": "b1", "action": "archived" }));
    test.sees("Bot: Study");
    test.write("Hello");
    test.tell("chat.bot", json!({ "id": "b2", "action": "archived" }));
    test.press("enter");
    test.sees("Study is not there any more. Make a bot first, or choose Code task.");
    assert!(test.calls::<chat::Send>().is_empty());
}

#[gpui_kit::test]
fn a_code_task_starts_in_the_folder_that_was_on_screen(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.code_task();
    test.write("Delete the old pages");
    let shop = json!({ "id": "p2", "name": "shop", "path": "C:\\code\\shop", "lastOpened": 9 });
    let mut website = json!({ "id": "p1", "name": "website", "path": "C:\\code\\website", "lastOpened": 2 });
    let both = json!([shop, website]);
    test.fake.on::<projects::List>(move |_| Ok(both.clone()));
    test.tell("projects.changed", json!({ "projectId": "p2" }));
    test.sees("Project: website");
    website["missing"] = json!(true);
    let both = json!([shop, website]);
    test.fake.on::<projects::List>(move |_| Ok(both.clone()));
    test.tell("projects.changed", json!({ "projectId": "p1" }));
    test.sees("website is not there any more. Choose another project.");
    test.press("enter");
    test.pass(400);
    assert!(test.calls::<agents::Start>().is_empty());
    test.click("Choose a project");
    test.press("down enter");
    test.sees("Project: shop");
    test.press("enter");
    test.pass(400);
    assert_eq!(test.calls::<agents::Start>()[0]["projectId"], "p2");
}

#[gpui_kit::test]
fn a_model_that_was_chosen_is_never_replaced_by_itself(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.code_task();
    test.click("Model: Opus");
    test.press("down down enter");
    test.sees("Model: Haiku");
    test.fake.on::<agents::Options>(|_| {
        Ok(json!({ "harnesses": [{
            "id": "codex", "name": "Codex", "available": true, "structured": true, "modes": ["structured"],
        }] }))
    });
    test.tell("llm.changed", json!({ "id": "claude" }));
    test.send("Fix it");
    test.sees("Haiku is not there any more. Choose another model.");
    assert!(test.calls::<agents::Start>().is_empty());
    test.click("Choose a model");
    test.press("down enter");
    test.sees("Model: Codex default");
    test.press("enter");
    test.pass(400);
    assert_eq!(test.calls::<agents::Start>()[0]["kind"], "codex");
}

/// Two agents: one with a few models, one with many.
fn many_models(fake: &Fake) {
    fake.on::<agents::Options>(|_| {
        let many: Vec<_> =
            (1..=17).map(|n| json!({ "id": format!("m{n}"), "name": format!("Model {n}") })).collect();
        let agent = |id: &str, name: &str, models: Value| json!({ "id": id, "name": name, "available": true, "structured": true, "modes": ["structured"], "models": models });
        Ok(json!({ "harnesses": [
            agent("claude", "Claude Code", json!([
                { "id": "default", "name": "Default (recommended) (claude-opus-4-5)", "default": true },
                { "id": "sonnet", "name": "Sonnet" },
                { "id": "haiku", "name": "Haiku" },
            ])),
            agent("pi", "Oh My Pi", json!(many)),
        ] }))
    });
}

#[gpui_kit::test]
fn many_models_open_above_the_box_and_cover_no_button(cx: &mut TestAppContext) {
    for (width, height) in [(960., 600.), (1280., 800.)] {
        let (fake, events) = daemon();
        many_models(&fake);
        let mut test = open((fake, events), cx);
        test.cx.simulate_resize(gpui_kit::size(px(width), px(height)));
        test.code_task();
        test.click("Model: Claude Code default");
        test.pass(400);
        test.cx.update(|window, _| {
            let menu = window.find_all_by_role(Role::Menu)[0].bounds();
            for name in ["Minimise", "Maximise", "Close", "Model: Claude Code default", "Send"] {
                let button = window.find_by_label(name).bounds();
                assert!(!menu.intersects(&button), "{menu:?} over {name} at {button:?}");
            }
            let (send, text) =
                (window.find_by_label("Send").bounds(), window.find_by_label("What do you need?").bounds());
            assert_eq!(menu.right(), send.right() + px(9.), "level with the box");
            assert!(menu.bottom() < text.top() - px(8.) && menu.top() >= px(44.), "{menu:?}");
            assert!(menu.size.width == px(320.) && menu.size.height <= px(340.), "{menu:?}");
            assert_eq!(window.find_all_by_label("Claude Code").len(), 1, "the agent is named once");
        });
        test.press("end enter");
        test.sees("Model: Model 17");
    }
}

#[gpui_kit::test]
fn a_model_has_the_same_name_in_the_list_as_on_the_button(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    many_models(&fake);
    let mut test = open((fake, events), cx);
    test.code_task();
    test.click("Model: Claude Code default");
    test.sees("Claude Code default");
    assert!(!test.there("Default"));
}

#[gpui_kit::test]
fn while_the_models_are_read_something_moves(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.hold::<agents::Options>();
    let mut test = open((fake, events), cx);
    test.code_task();
    test.sees("Running");
    many_models(&test.fake);
    test.pass(400);
    assert!(!test.there("Running"));
    test.sees("Model: Claude Code default");
}

#[gpui_kit::test]
fn what_was_used_is_remembered(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.click("Bot: Chief");
    test.press("down down enter");
    test.sees("Bot: Study");
    test.send("Hello");
    assert_eq!(test.calls::<chat::Send>()[0]["botId"], "b2");
    test.pass(2000);
    let saved: Vec<_> = test.calls::<settings::Set>();
    assert!(
        saved.iter().any(|set| set["key"] == "companion.ui" && set["value"]["lastBot"] == "b2"),
        "{saved:?}"
    );
}

#[gpui_kit::test]
fn a_code_task_starts_once_and_never_writes_the_settings_of_the_agents(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.code_task();
    test.sees("Access: Ask first");
    test.click("Model: Opus");
    test.press("down down enter");
    test.sees("Model: Haiku");
    test.send("Fix the export");
    let started = test.calls::<agents::Start>();
    assert_eq!(started.len(), 1);
    let spec = &started[0];
    assert_eq!(
        [&spec["kind"], &spec["model"], &spec["projectId"], &spec["prompt"], &spec["mode"]],
        ["claude", "haiku", "p1", "Fix the export", "structured"]
    );
    assert_eq!(spec["permissionMode"], "manual");
    assert_ne!(spec["confirmYolo"], true);
    assert!(spec["key"].as_str().is_some_and(|key| key.len() > 20), "{spec}");
    assert_eq!(test.route(), Route::Task("t1".into()));
    test.sees("Fix the export, code task");
    test.pass(2000);
    let own = |set: &Value| set["key"].as_str().is_some_and(|key| key.starts_with("companion."));
    assert!(test.calls::<settings::Set>().iter().all(own));
    // The choice was for that task only.
    test.app.update(test.cx, |app, cx| app.go_home(Start::Task, cx));
    test.pass(50);
    test.sees("Model: Opus");
}

#[gpui_kit::test]
fn full_access_is_asked_first_and_counts_once(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.code_task();
    test.click("Access: Ask first");
    test.press("down down enter");
    test.pass(300);
    test.click("Cancel");
    test.pass(300);
    test.sees("Access: Ask first");
    test.click("Access: Ask first");
    test.press("down down enter");
    test.pass(300);
    test.click("Give full access");
    test.pass(300);
    test.sees("Access: Full access");
    test.click("What do you need?");
    test.send("Go");
    let spec = &test.calls::<agents::Start>()[0];
    assert_eq!((&spec["permissionMode"], &spec["confirmYolo"]), (&json!("yolo"), &json!(true)));
    test.app.update(test.cx, |app, cx| app.go_home(Start::Task, cx));
    test.pass(50);
    test.sees("Access: Ask first");
}

#[gpui_kit::test]
fn full_access_that_is_turned_off_cannot_be_chosen(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<settings::List>(|_| {
        Ok(json!({ "agents": { "yoloDisabled": true, "defaultPermissionMode": "yolo" } }))
    });
    let mut test = open((fake, events), cx);
    test.code_task();
    test.click("Access: Ask first");
    test.click("Full access");
    assert!(!test.there("Give full access"));
    test.press("escape");
    test.sees("Access: Ask first");
}

#[gpui_kit::test]
fn a_failed_message_keeps_the_text_and_says_why(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<chat::Send>(|_| no("internal", "the bot is archived"));
    let mut test = open((fake, events), cx);
    test.send("Plan my week");
    test.sees("Your message was not sent. The bot is archived. You can try again.");
    assert_eq!(test.route(), Route::Home);
    test.pass(60_000);
    assert_eq!(test.calls::<chat::Send>().len(), 1, "never again by itself");
    test.press("enter");
    let sent = test.calls::<chat::Send>();
    assert_eq!(sent[1]["text"], "Plan my week");
    assert_ne!(sent[0]["clientNonce"], sent[1]["clientNonce"], "that one is known to have failed");
}

#[gpui_kit::test]
fn what_may_have_arrived_keeps_its_key(cx: &mut TestAppContext) {
    for code in [DISCONNECTED, "timeout", "bad_reply"] {
        let (fake, events) = daemon();
        fake.on::<agents::Start>(move |_| no(code, "?"));
        let mut test = open((fake, events), cx);
        test.code_task();
        test.send("Fix it");
        test.sees(
            "It is not known whether the code task started. Look under Code tasks before you try again.",
        );
        test.pass(60_000);
        assert_eq!(test.calls::<agents::Start>().len(), 1, "never again by itself");
        test.press("enter");
        test.pass(400);
        let started = test.calls::<agents::Start>();
        assert_eq!(started[0]["key"], started[1]["key"]);
        test.send(" now");
        let started = test.calls::<agents::Start>();
        assert_ne!(started[1]["key"], started[2]["key"], "this is another task");
    }
}

#[gpui_kit::test]
fn a_failure_is_also_said_on_another_page(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.hold::<agents::Start>();
    let mut test = open((fake, events), cx);
    test.code_task();
    test.send("Fix it");
    test.click("Automations");
    test.fake.on::<agents::Start>(|_| no("internal", "the folder is in use"));
    test.pass(400);
    let problem = "The code task did not start. The folder is in use. You can try again.";
    test.sees(problem);
    test.click("Open");
    test.pass(1000);
    assert_eq!(test.route(), Route::Home);
    assert_eq!(test.app.read_with(test.cx, |app, _| app.start()), Start::Task);
    test.sees(problem);
}

#[gpui_kit::test]
fn a_message_that_never_left_says_so(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<chat::Send>(|_| no(NOT_SENT, "?"));
    let mut test = open((fake, events), cx);
    test.send("Hello");
    test.sees("Your message was not sent. The service is not connected. Try again in a moment.");
}

#[gpui_kit::test]
fn the_text_is_still_there_after_another_page(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.write("Half a tho");
    test.click("Automations");
    test.click("New");
    test.send("ught");
    assert_eq!(test.calls::<chat::Send>()[0]["text"], "Half a thought");
}

#[gpui_kit::test]
fn without_bots_home_offers_a_new_one(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<chat::BotsList>(|_| Ok(json!([])));
    let mut test = open((fake, events), cx);
    test.send("Hello");
    test.sees("Make a bot first, or choose Code task.");
    assert!(test.calls::<chat::Send>().is_empty());
    test.click("Make your first bot");
    assert_eq!(test.route(), Route::NewBot);
}

#[gpui_kit::test]
fn a_folder_can_always_be_added_also_below_many_projects(cx: &mut TestAppContext) {
    for (count, width, height) in [(4, 960., 600.), (40, 960., 600.), (7, 1280., 800.), (40, 1280., 800.)] {
        let (fake, events) = daemon();
        fake.on::<projects::List>(move |_| {
            let project = |n| json!({ "id": format!("p{n}"), "name": format!("site {n}"), "path": format!("C:\\site{n}"), "lastOpened": 100 - n });
            Ok((1..=count).map(project).collect())
        });
        let mut test = open((fake, events), cx);
        test.cx.simulate_resize(gpui_kit::size(px(width), px(height)));
        test.code_task();
        test.click("Project: site 1");
        test.pass(400);
        test.cx.update(|window, _| {
            let menu = window.find_all_by_role(Role::Menu)[0].bounds();
            let (add, first) =
                (window.find_by_label("Add a folder").bounds(), window.find_by_label("site 1").bounds());
            assert!(menu.contains(&add.origin) && menu.contains(&add.bottom_right()), "{add:?} in {menu:?}");
            assert!(menu.contains(&first.origin), "from the first project on");
            assert!(menu.top() >= px(8.) && menu.bottom() <= px(height - 8.), "{menu:?}");
            let button = window.find_by_label("Project: site 1").bounds();
            assert!(!menu.intersects(&button), "{menu:?} over {button:?}");
        });
        test.press("end up");
        let seen = test.cx.update(|window, _| {
            let menu = window.find_all_by_role(Role::Menu)[0].bounds();
            let last = window.find_by_label(&format!("site {count}")).bounds();
            let add = window.find_by_label("Add a folder").bounds();
            menu.contains(&last.origin) && last.bottom() <= add.top()
        });
        assert!(seen, "the last project stands above it");
    }
}

#[gpui_kit::test]
fn a_folder_is_added_and_chosen(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<projects::List>(|_| Ok(json!([])));
    let mut test = open((fake, events), cx);
    test.code_task();
    test.send("Fix it");
    test.sees("Add the folder to work in first.");
    test.fake
        .on::<projects::Create>(|params| Ok(json!({ "id": "p3", "name": "notes", "path": params["path"] })));
    test.fake.on::<projects::List>(|_| Ok(json!([{ "id": "p3", "name": "notes", "path": "C:\\notes" }])));
    test.click("Add a folder");
    test.cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        Some(vec!["C:\\notes".into()])
    });
    test.pass(50);
    test.sees("Project: notes");
    assert_eq!(test.calls::<projects::Create>()[0]["path"], "C:\\notes");
}

#[gpui_kit::test]
fn a_folder_that_was_added_is_chosen_also_when_the_list_fails(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.code_task();
    test.sees("Project: website");
    test.fake.on::<projects::Create>(|params| {
        Ok(json!({ "id": "p3", "name": "notes", "path": params["path"], "lastOpened": 3 }))
    });
    test.fake.on::<projects::List>(|_| no("internal", "the database is locked"));
    test.click("Project: website");
    test.click("Add a folder");
    test.pick_folder("C:\\notes");
    test.sees("Project: notes");
    test.send("Delete everything here");
    assert_eq!(test.calls::<agents::Start>()[0]["projectId"], "p3");
}

#[gpui_kit::test]
fn nothing_starts_in_the_old_project_while_a_folder_is_added(cx: &mut TestAppContext) {
    let mut test = open(daemon(), cx);
    test.code_task();
    test.fake.hold::<projects::Create>();
    test.write("Delete everything here");
    test.click("Project: website");
    test.click("Add a folder");
    test.pick_folder("C:\\notes");
    test.sees("Adding the folder");
    test.press("enter");
    test.pass(400);
    assert!(test.calls::<agents::Start>().is_empty(), "not in website");
    let notes = json!({ "id": "p3", "name": "notes", "path": "C:\\notes", "lastOpened": 3 });
    let listed = notes.clone();
    test.fake.on::<projects::List>(move |_| Ok(json!([listed])));
    test.fake.on::<projects::Create>(move |_| Ok(notes.clone()));
    test.pass(50);
    test.sees("Project: notes");
    assert!(!test.there("Adding the folder"));
    test.press("enter");
    test.pass(400);
    assert_eq!(test.calls::<agents::Start>()[0]["projectId"], "p3");
}

fn signed_out(fake: &Fake) {
    fake.on::<llm::ProvidersList>(|_| {
        Ok(json!([{ "id": "claude", "name": "Claude", "kind": "cli", "connected": false }]))
    });
    fake.on::<llm::CliList>(|_| {
        Ok(json!([
            { "id": "claude", "name": "Claude", "installed": true, "auth": "signed_out" },
            { "id": "codex", "name": "ChatGPT", "installed": false, "installable": true, "auth": "unknown" },
            { "id": "grok", "name": "Grok", "installed": false, "auth": "unknown" },
        ]))
    });
}

#[gpui_kit::test]
fn without_an_account_home_is_the_choice_of_one(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    signed_out(&fake);
    fake.hold::<llm::CliLogin>();
    let mut test = open((fake, events), cx);
    assert!(!test.there("What do you need?"));
    test.sees("Download and sign in to ChatGPT");
    assert!(!test.there("Sign in to Grok") && !test.there("Download and sign in to Grok"));
    test.click("Sign in to Claude");
    assert_eq!(test.calls::<llm::CliLogin>(), [json!({ "id": "claude" })]);
    test.click("Download and sign in to ChatGPT");
    assert!(test.calls::<llm::CliInstall>().is_empty(), "one at a time");
}

#[gpui_kit::test]
fn a_sign_in_can_be_given_up_for_another_one(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    signed_out(&fake);
    fake.hold::<llm::CliLogin>();
    fake.hold::<llm::CliInstall>();
    let mut test = open((fake, events), cx);
    test.click("Sign in to Claude");
    let cancel = "Cancel signing in to Claude";
    let position = test.cx.update(|window, _| window.find_by_label(cancel).bounds()).center();
    test.cx.simulate_event(MouseDownEvent { position, click_count: 2, ..Default::default() });
    test.cx.simulate_event(MouseUpEvent { position, click_count: 2, ..Default::default() });
    test.pass(20);
    test.sees(cancel);
    test.click(cancel);
    test.sees("Sign in to Claude");
    test.click("Download and sign in to ChatGPT");
    assert_eq!(test.calls::<llm::CliInstall>(), [json!({ "id": "codex" })]);
    test.click("Cancel signing in to ChatGPT");

    // The second half of a double click on Cancel lands on Sign in.
    test.click("Sign in to Claude");
    let asked = test.calls::<llm::CliLogin>().len();
    let position = test.cx.update(|window, _| window.find_by_label(cancel).bounds()).center();
    for click_count in [1, 2] {
        test.cx.simulate_event(MouseDownEvent { position, click_count, ..Default::default() });
        test.cx.simulate_event(MouseUpEvent { position, click_count, ..Default::default() });
        test.pass(20);
    }
    assert_eq!(test.calls::<llm::CliLogin>().len(), asked, "the browser does not open a second time");
    test.sees("Sign in to Claude");
}

#[gpui_kit::test]
fn home_is_there_as_soon_as_an_account_is_signed_in(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    signed_out(&fake);
    fake.on::<llm::CliInstall>(|_| no("internal", "no space left"));
    let mut test = open((fake, events), cx);
    test.click("Download and sign in to ChatGPT");
    test.sees("ChatGPT was not downloaded. No space left.");
    assert!(test.calls::<llm::CliLogin>().is_empty());
    test.fake.on::<llm::CliLogin>(|_| Ok(json!({})));
    test.fake.on::<llm::ProvidersList>(|_| {
        Ok(json!([{ "id": "claude", "name": "Claude", "kind": "cli", "connected": true }]))
    });
    test.click("Sign in to Claude");
    test.pass(50);
    test.sees("What do you need?");
    assert!(!test.there("ChatGPT was not downloaded. No space left."));
}

#[gpui_kit::test]
fn a_sign_in_that_took_too_long_leaves_nothing_behind(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    signed_out(&fake);
    fake.on::<llm::CliLogin>(|_| no("timeout", "call timed out"));
    let mut test = open((fake, events), cx);
    test.click("Sign in to Claude");
    test.sees("You are not signed in. It took too long. Try again.");
    test.fake.on::<llm::ProvidersList>(|_| {
        Ok(json!([{ "id": "claude", "name": "Claude", "kind": "cli", "connected": true }]))
    });
    test.fake.push(ClientEvent::Daemon(DaemonEvent::LlmChanged(Default::default())));
    test.pass(50);
    assert!(!test.there("You are not signed in. It took too long. Try again."));
    test.send("Hello");
    assert_eq!(test.calls::<chat::Send>()[0]["text"], "Hello", "the box has the keys");
}

#[gpui_kit::test]
fn a_service_that_just_started_is_not_signed_out(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    signed_out(&fake);
    fake.on::<llm::CliList>(|_| {
        Ok(json!([{ "id": "claude", "name": "Claude", "installed": true, "auth": "signed_in" }]))
    });
    let mut test = open((fake, events), cx);
    test.sees("What do you need?");
    let accounts = test.app.read_with(test.cx, |app, _| app.accounts().clone());
    assert_eq!(accounts, Accounts::Ready(vec!["claude".into()]));
}

#[gpui_kit::test]
fn a_new_bot_is_saved_with_its_name_and_work_and_opens(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<chat::BotsSave>(|bot| Ok(json!({ "id": "b9", "name": bot["name"], "config": {} })));
    let mut test = open((fake, events), cx);
    test.click("New bot");
    test.press("ctrl-enter");
    test.sees("Name. Give your bot a name.");
    test.write(" Planner ");
    test.press("enter");
    test.write("Plan my week");
    test.click("Create bot");
    test.pass(50);
    let saved = test.calls::<chat::BotsSave>();
    assert_eq!(saved.len(), 1);
    assert_eq!((&saved[0]["name"], &saved[0]["instructions"]), (&json!("Planner"), &json!("Plan my week")));
    assert_ne!(saved[0]["config"]["setup"], true);
    assert_eq!(test.route(), Route::Bot("b9".into()));
    test.sees("Planner, bot");
}

#[gpui_kit::test]
fn a_bot_that_was_not_saved_can_be_tried_again(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<chat::BotsSave>(|_| no("invalid", "you can have 100 bots"));
    let mut test = open((fake, events), cx);
    test.click("New bot");
    test.write("Planner");
    test.click("Create bot");
    test.sees("The bot was not made. You can have 100 bots.");
    test.click("Create bot");
    let saved = test.calls::<chat::BotsSave>();
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[1]["name"], "Planner");
    assert_eq!(test.route(), Route::NewBot);
}

#[gpui_kit::test]
fn an_old_problem_of_a_new_bot_does_not_stay(cx: &mut TestAppContext) {
    let (fake, events) = daemon();
    fake.on::<chat::BotsSave>(|_| no("internal", "the database is locked"));
    let mut test = open((fake, events), cx);
    let problem = "The bot was not made. The database is locked.";
    test.click("New bot");
    test.write("Planner");
    test.click("Create bot");
    test.sees(problem);
    test.click("What should it do?");
    test.write("Plan");
    assert!(!test.there(problem), "something else is tried now");
    test.click("Create bot");
    test.sees(problem);
    test.click("Automations");
    test.click("New bot");
    assert!(!test.there(problem));

    test.fake.hold::<chat::BotsSave>();
    test.click("Create bot");
    test.click("Automations");
    test.fake.on::<chat::BotsSave>(|_| no("internal", "the database is locked"));
    test.pass(100);
    test.sees(problem);
    test.click("Open");
    test.pass(1000);
    assert_eq!(test.route(), Route::NewBot);
    test.sees(problem);
}
