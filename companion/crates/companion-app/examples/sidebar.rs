//! The window with every mark, without a service: `cargo run -p companion-app --example sidebar -- dark many request`.
//! `dark` is the mode, `many` adds 300 bots, `request` one line at the top, `long` one with a long text, and `broken` refuses every change.
#![windows_subsystem = "windows"]

use companion_app::{app::App, shell, ui};
use companion_client::Fake;
use companion_protocol::{Method, RpcError, agents, automations, chat, policy, projects, sandbox, settings};
use serde_json::{Value, json};

fn bot(id: usize, name: &str, color: &str, more: Value) -> Value {
    let said = json!({ "role": "user", "text": "Hi", "at": 1000 - id });
    let bot =
        json!({ "id": format!("b{id}"), "name": name, "color": color, "config": {}, "lastMessage": said });
    with(bot, more)
}

/// Newer than any day on which this runs, so that it never counts as an older one.
fn task(id: usize, name: &str, project: &str, more: Value) -> Value {
    let at = format!("2099-01-01T00:{:02}:00Z", 59 - id);
    let task = json!({
        "id": format!("t{id}"), "title": name, "projectId": project, "status": "stopped", "turns": 1,
        "startedAt": at, "updatedAt": at,
    });
    with(task, more)
}

fn with(mut value: Value, more: Value) -> Value {
    if let (Some(value), Value::Object(more)) = (value.as_object_mut(), more) {
        value.extend(more);
    }
    value
}

fn bots(many: bool) -> Value {
    let long = "The one that reads every invoice of the year 🧾 and שלום ".repeat(4);
    let long: String = long.chars().take(200).collect();
    let says =
        |awaiting: bool| json!({ "role": "assistant", "text": "Hi", "at": 2000, "awaiting": awaiting });
    let mut bots = vec![
        bot(1, "Chief", "blue", json!({ "config": { "pinned": true, "computer": true } })),
        bot(2, "Study", "green", json!({ "running": true })),
        bot(3, &long, "orange", json!({ "lastMessage": says(true) })),
        bot(4, "Trips 🏔️ and 🍜 food", "", json!({ "lastMessage": says(false) })),
        bot(5, "עוזר אישי לבית", "", Value::Null),
        bot(6, "Household", "", Value::Null),
    ];
    let more = if many { 300 } else { 0 };
    bots.extend((7..7 + more).map(|id| bot(id, &format!("Bot {id}"), "", Value::Null)));
    json!(bots)
}

fn tasks() -> Value {
    json!([
        task(1, "Fix headings in PDF export", "p1", json!({ "status": "needs-you" })),
        task(
            2,
            "Faster image uploads",
            "p1",
            json!({ "status": "working", "live": true, "dir": "C:\\w\\2", "worktreeOwned": true })
        ),
        task(
            3,
            "Newsletter form",
            "p1",
            json!({ "status": "done", "dir": "C:\\w\\3", "worktreeOwned": true })
        ),
        task(4, "Move the settings page to the new layout", "p2", json!({ "status": "failed" })),
        task(5, "Clean up old migrations", "p2", json!({ "startedAt": "2025-01-01T00:00:00Z" })),
        task(
            6,
            "Try another font",
            "p2",
            json!({ "startedAt": "2020-01-01T00:00:00Z", "updatedAt": "2020-01-01T00:00:00Z" })
        ),
    ])
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| args.iter().any(|arg| arg == name);
    let (dark, many, request, broken) = (has("dark"), has("many"), has("request"), has("broken"));

    let (fake, events) = Fake::start();
    fake.on::<chat::BotsList>(move |_| Ok(bots(many)));
    fake.on::<agents::List>(|_| Ok(tasks()));
    fake.on::<projects::List>(|_| {
        Ok(json!([
            { "id": "p1", "name": "website", "path": "C:\\code\\website" },
            { "id": "p2", "name": "companion", "path": "C:\\code\\companion" },
        ]))
    });
    let asked = |id: &str, detail: &str| json!({ "id": id, "actor": "cli", "action": "git.push", "resource": "website", "detail": detail });
    let waiting = if has("long") {
        let lines: String = (1..=60).map(|n| format!("{n}. The weekly note number {n} is read.\n")).collect();
        json!([asked("r1", &format!("Read the notes of this week.\n{lines}rm -rf C:\\code"))])
    } else if request {
        json!([asked("r1", "Push 3 commits to main"), asked("r2", "Run it")])
    } else {
        json!([])
    };
    fake.on::<policy::PendingList>(move |_| Ok(waiting.clone()));
    fake.on::<automations::ApprovalsList>(|_| Ok(Value::Null));
    fake.on::<sandbox::HandoffGet>(|params| Ok(json!({ "botId": params["botId"], "pending": false })));
    let mode = if dark { "dark" } else { "light" };
    fake.on::<settings::List>(move |_| {
        let seen = json!({ "since": 1500, "bots": {}, "tasks": {} });
        Ok(json!({ "companion.ui": { "theme": "Companion", "mode": mode }, "companion.seen": seen }))
    });
    fake.on::<settings::Set>(|_| Ok(Value::Null));
    if broken {
        refuse::<chat::BotsPin>(&fake);
        refuse::<agents::SetPinned>(&fake);
        refuse::<chat::BotsArchive>(&fake);
        refuse::<agents::Rename>(&fake);
    } else {
        fake.on::<chat::BotsPin>(|_| Ok(Value::Null));
        fake.on::<chat::BotsArchive>(|_| Ok(Value::Null));
        fake.on::<policy::Resolve>(|_| Ok(Value::Null));
        fake.on::<agents::Stop>(|_| Ok(Value::Null));
        fake.on::<agents::Remove>(|_| Ok(Value::Null));
    }

    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        ui::init(cx);
        shell::init(cx);
        let app = App::install(fake, events, cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        shell::open(app, cx).detach();
    });
}

fn refuse<M: Method>(fake: &Fake) {
    fake.on::<M>(|_| Err(RpcError::new("internal", "the database is locked")));
}
