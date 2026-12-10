//! Home and New bot, without a service: `cargo run -p companion-app --example home -- dark task`.
//! `dark` is the mode and `task` starts with a code task. `still` and `off` are the settings of the scene.
//! `empty` has no bots or projects, `out` no account, `broken` refuses everything, and `slow` never answers.
//! After four seconds `gone` loses the first bot and project, and `late` refuses what was sent.
//! `many` has twenty-one models and twenty-four projects, and `looking` never finds one.
//! `front` moves as if the window is in front. Only a build with debug assertions does that.
#![windows_subsystem = "windows"]

use std::time::Duration;

use companion_app::{
    app::{App, Start},
    shell, ui,
};
use companion_client::{ClientEvent, Fake};
use companion_protocol::{
    DaemonEvent, Method, RpcError, agents, automations, chat, llm, policy, projects, sandbox, settings,
};
use serde_json::{Value, json};

fn bots() -> Value {
    let bot = |id: &str, name: &str, color: &str, about: &str, at: i64| {
        let said = json!({ "role": "user", "text": "Hi", "at": at });
        json!({ "id": id, "name": name, "color": color, "description": about, "config": {}, "lastMessage": said })
    };
    json!([
        bot("b1", "Chief", "blue", "Mail, calendar and this PC", 4),
        bot("b2", "Study", "green", "Courses and deadlines", 3),
        bot("b3", "Trips", "orange", "", 2),
        bot("b4", "The one that reads every invoice of the year", "", "Invoices", 1),
    ])
}

fn projects(many: bool) -> Value {
    let project = |n: i64, name: &str, folder: &str, missing: bool| json!({ "id": format!("p{n}"), "name": name, "path": folder, "lastOpened": 100 - n, "missing": missing });
    let mut all = vec![
        project(1, "website", "C:\\code\\website", false),
        project(2, "companion", "C:\\code\\companion", false),
        project(3, "notes", "C:\\code\\notes", false),
        project(4, "old-site", "D:\\old-site", true),
    ];
    if many {
        let more = |n| project(n, &format!("project-{n}"), &format!("C:\\code\\project-{n}"), false);
        all.extend((5..=24).map(more));
    }
    json!(all)
}

fn agents(many: bool) -> Value {
    let modes = json!([{ "mode": "manual", "available": true }, { "mode": "yolo", "available": true }]);
    let agent = |id: &str, name: &str, models: Value| {
        json!({
            "id": id, "name": name, "available": true, "structured": true, "modes": ["structured"],
            "permissionModes": modes, "models": models,
        })
    };
    let mut all = vec![
        agent(
            "claude",
            "Claude Code",
            json!([
                { "id": "default", "name": "Default (recommended) (claude-opus-4-5)", "default": true },
                { "id": "sonnet", "name": "Sonnet 4.5" },
                { "id": "haiku", "name": "Haiku 4.5" },
            ]),
        ),
        agent("codex", "Codex", json!([{ "id": "gpt-5.1-codex", "name": "GPT-5.1 Codex", "default": true }])),
    ];
    if many {
        let name = |n| json!({ "id": format!("m{n}"), "name": format!("Open model {n}") });
        let more: Vec<_> = (1..=17).map(name).collect();
        all.push(agent("pi", "Oh My Pi", json!(more)));
    }
    json!({ "harnesses": all })
}

fn refuse<M: Method>(fake: &Fake) {
    fake.on::<M>(|_| Err(RpcError::new("internal", "the database is locked")));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| args.iter().any(|arg| arg == name);
    if has("front") {
        // SAFETY: nothing else runs yet.
        unsafe { std::env::set_var("COMPANION_IN_FRONT", "1") };
    }
    let (empty, out, start) = (has("empty"), has("out"), if has("task") { Start::Task } else { Start::Bot });
    let mode = if has("dark") { "dark" } else { "light" };
    let scene = ["still", "off"].into_iter().find(|name| has(name)).unwrap_or("alive");

    let (fake, events) = Fake::start();
    fake.on::<chat::BotsList>(move |_| Ok(if empty { json!([]) } else { bots() }));
    let many = has("many");
    fake.on::<projects::List>(move |_| Ok(if empty { json!([]) } else { projects(many) }));
    fake.on::<agents::List>(|_| Ok(json!([])));
    fake.on::<policy::PendingList>(|_| Ok(Value::Null));
    fake.on::<automations::ApprovalsList>(|_| Ok(Value::Null));
    fake.on::<sandbox::HandoffGet>(|params| Ok(json!({ "botId": params["botId"], "pending": false })));
    fake.on::<settings::List>(move |_| {
        Ok(json!({ "companion.ui": { "theme": "Companion", "mode": mode, "homeScene": scene } }))
    });
    fake.on::<settings::Set>(|_| Ok(Value::Null));
    fake.on::<llm::ProvidersList>(move |_| {
        Ok(json!([{ "id": "claude", "name": "Claude", "kind": "cli", "connected": !out }]))
    });
    fake.on::<llm::CliList>(|_| {
        Ok(json!([
            { "id": "claude", "name": "Claude", "installed": true, "auth": "signed_out" },
            { "id": "codex", "name": "ChatGPT", "installed": false, "installable": true, "auth": "unknown" },
            { "id": "grok", "name": "Grok", "installed": false, "auth": "unknown" },
        ]))
    });
    fake.hold::<llm::CliLogin>();
    if has("looking") {
        fake.hold::<agents::Options>();
    } else {
        fake.on::<agents::Options>(move |_| Ok(agents(many)));
    }
    if has("broken") {
        refuse::<chat::Send>(&fake);
        refuse::<agents::Start>(&fake);
        refuse::<chat::BotsSave>(&fake);
        refuse::<llm::CliInstall>(&fake);
    } else if has("slow") || has("late") {
        fake.hold::<chat::Send>();
        fake.hold::<agents::Start>();
    } else {
        fake.on::<chat::Send>(|_| Ok(json!({})));
        fake.on::<agents::Start>(|spec| {
            let at = "2099-01-01T00:00:00Z";
            Ok(json!({
                "id": "t1", "title": spec["prompt"], "projectId": spec["projectId"], "status": "working",
                "startedAt": at, "updatedAt": at,
            }))
        });
        fake.on::<chat::BotsSave>(|bot| Ok(json!({ "id": "b9", "name": bot["name"], "config": {} })));
    }

    let (gone, late, after) = (has("gone"), has("late"), fake.clone());
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        ui::init(cx);
        shell::init(cx);
        let app = App::install(fake, events, cx);
        app.update(cx, |app, cx| app.go_home(start, cx));
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        shell::open(app, cx).detach();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            if late {
                refuse::<chat::Send>(&after);
                after.on::<agents::Start>(|_| Err(RpcError::new("timeout", "call timed out")));
            }
            if gone {
                after.on::<projects::List>(move |_| Ok(projects(many).as_array().unwrap()[1..].into()));
                let bot = json!({ "id": "b1", "action": "archived" });
                for (topic, data) in [("chat.bot", bot), ("projects.changed", json!({ "projectId": "p1" }))] {
                    after.push(ClientEvent::Daemon(DaemonEvent::parse(topic, data).unwrap()));
                }
            }
        })
        .detach();
    });
}
