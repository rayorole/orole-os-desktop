//! Rules of the protocol that hold for every message.

use std::time::Duration;

use companion_protocol::{
    DaemonEvent, Empty, Incoming, MAX_FRAME, Method, PROTOCOL_VERSION, RpcError, Time,
    agents::{self, EventBody},
    chat, daemon, decode, encode, llm, notifications, policy, settings,
};
use serde_json::{Value, json};

#[test]
fn a_request_is_one_line() {
    let line = encode(7, chat::Send::NAME, &json!({"text": "two\nlines"}));
    assert_eq!(line.last(), Some(&b'\n'));
    assert_eq!(line.iter().filter(|b| **b == b'\n').count(), 1);
    let sent: Value = serde_json::from_slice(&line).unwrap();
    assert_eq!(sent, json!({"id": 7, "method": "chat.send", "params": {"text": "two\nlines"}}));
}

#[test]
fn replies_errors_and_events_are_told_apart() {
    let reply = decode(br#"{"id":3,"result":{"ok":true}}"#).unwrap();
    assert_eq!(reply, Incoming::Reply { id: 3, result: Ok(json!({"ok": true})) });
    let null = decode(b"{\"id\":4,\"result\":null}\n").unwrap();
    assert_eq!(null, Incoming::Reply { id: 4, result: Ok(Value::Null) });

    let failed = decode(br#"{"id":5,"error":{"code":"not_found","message":"No such bot"}}"#).unwrap();
    let Incoming::Reply { id: 5, result: Err(error) } = failed else { panic!("{failed:?}") };
    assert!(error.is("not_found") && !error.is("timeout"));
    assert_eq!(error.to_string(), "No such bot");

    // Go leaves out id 0: the answer to a request it could not read.
    let unread = decode(br#"{"error":{"code":"bad_request","message":"malformed request"}}"#).unwrap();
    assert!(matches!(unread, Incoming::Reply { id: 0, result: Err(_) }));

    let event = decode(br#"{"event":"chat.bot","data":{"id":"b"},"later":1}"#).unwrap();
    assert_eq!(event, Incoming::Event { topic: "chat.bot".into(), data: json!({"id": "b"}) });

    for bad in [&b""[..], b"{}", b"[]", b"hello", b"{\"id\":1", b"\xff\xfe"] {
        assert!(decode(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn too_large_line_is_refused() {
    let line = |size: usize| {
        let (start, end) = (&br#"{"id":1,"result":""#[..], &br#""}"#[..]);
        let mut line = start.to_vec();
        line.resize(size - end.len(), b'x');
        line.extend(end);
        line
    };
    let mut largest = line(MAX_FRAME);
    assert_eq!(largest.len(), MAX_FRAME);
    largest.push(b'\n'); // the line end is not part of the limit
    assert!(decode(&largest).is_ok());
    assert!(decode(&line(MAX_FRAME + 1)).unwrap_err().to_string().contains("too large"));
}

#[test]
fn half_an_emoji_does_not_lose_the_message() {
    // Tool input is passed on as the agent wrote it, and JavaScript writes a cut emoji as a lone surrogate.
    let line =
        r#"{"id":1,"result":["\ud83d","\ud83d\ude00","\ude00 \ud83dx","\\ud83d","\ud83d\ud83d\ude00"]}"#;
    let Incoming::Reply { result: Ok(result), .. } = decode(line.as_bytes()).unwrap() else { panic!() };
    assert_eq!(result, json!(["\u{fffd}", "😀", "\u{fffd} \u{fffd}x", "\\ud83d", "\u{fffd}😀"]));
    assert!(decode(br#"{"id":1,"result":"\ud83d"#).is_err(), "a cut line is still an error");
}

#[test]
fn a_deeply_nested_input_does_not_lose_the_message() {
    let nested =
        |levels: usize| format!("{}1{}", r#"{"a]\\\"":["#.repeat(levels / 2), "]}".repeat(levels / 2));
    let tasks = |input: &str| {
        let pending = format!(r#"{{"id":"p","input":{input},"inputJSON":{}}}"#, json!(input));
        let line = format!(r#"{{"id":1,"result":[{{"id":"a","pending":[{pending}]}},{{"id":"b"}}]}}"#);
        let Incoming::Reply { result: Ok(result), .. } = decode(line.as_bytes()).unwrap() else { panic!() };
        agents::List::decode(result).unwrap()
    };
    for (levels, whole) in [(2, true), (122, true), (124, false), (200, false), (60_000, false)] {
        let input = nested(levels);
        let tasks = tasks(&input);
        assert_eq!((tasks[0].id.as_str(), tasks[1].id.as_str()), ("a", "b"));
        let pending = &tasks[0].pending[0];
        assert_eq!(pending.input_json, input, "the exact text stays");
        let shown = pending.input.to_string();
        assert_eq!((shown == input, shown.contains("…")), (whole, !whole), "{levels}");
    }
    let both = format!(r#"{{"id":1,"result":["\ud83d",{}]}}"#, nested(200));
    assert!(decode(both.as_bytes()).is_ok());
    assert!(decode("[".repeat(MAX_FRAME).as_bytes()).is_err(), "a cut line is still an error");
}

#[test]
fn null_lists_are_empty() {
    assert_eq!(chat::BotsList::decode(Value::Null).unwrap(), []);
    assert_eq!(agents::List::decode(Value::Null).unwrap(), []);
    assert!(chat::BotsGet::decode(Value::Null).is_err(), "only a list may be null");

    let bot: chat::Bot = serde_json::from_value(json!({"id": "b", "config": {"tools": null}})).unwrap();
    assert!(bot.config.tools.is_empty() && bot.config.skills.is_empty());
    let task: agents::Session =
        serde_json::from_value(json!({"id": "t", "pending": null, "questions": null, "queue": null}))
            .unwrap();
    assert!(task.pending.is_empty() && task.questions.is_empty() && task.queue.is_empty());
    let card = chat::ui::Card::parse("table", r#"{"columns":null}"#).unwrap();
    assert!(matches!(card, chat::ui::Card::Table(t) if t.columns.is_empty() && t.rows.is_empty()));
}

#[test]
fn an_empty_result_may_be_missing() {
    assert_eq!(chat::Cancel::decode(Value::Null).unwrap(), Empty {});
    assert_eq!(chat::Cancel::decode(json!({"later": 1})).unwrap(), Empty {});
    assert_eq!(serde_json::to_value(Empty {}).unwrap(), json!({}));
}

#[test]
fn unknown_fields_never_fail() {
    let message: chat::Message = serde_json::from_value(
        json!({"id": "m", "later": {"a": [1]}, "parts": [{"type": "text", "later": 1}]}),
    )
    .unwrap();
    assert_eq!(message.parts[0].kind, chat::PartKind::Text);
}

#[test]
fn unknown_topics_are_not_an_error() {
    let event = DaemonEvent::parse("stocks.tick", json!([1, 2])).unwrap();
    assert_eq!(event, DaemonEvent::Unknown { topic: "stocks.tick".into() });
    assert!(DaemonEvent::parse("chat.message", json!("text")).is_err());
}

#[test]
fn unknown_fields_survive_a_bot_save() {
    let stored = json!({
        "id": "b", "name": "Ada", "greeting": "Hi",
        "config": {
            "tools": [{"id": "datetime", "zone": "CET"}],
            "memory": [{"scope": "user", "read": true, "write": false, "since": 4}],
            "tasks": {"harness": "claude", "budget": 5},
            "jarvis": {"hours": "day"},
            "limits": {"maxSteps": 3, "maxToolCalls": 4, "maxMinutes": 2},
            "theme": {"accent": "blue"},
        },
        "createdAt": 1, "updatedAt": 2, "running": true, "paused": true, "lastMessage": {"role": "user"},
    });
    let bot: chat::Bot = serde_json::from_value(stored.clone()).unwrap();
    let mut input = bot.input();
    input.name = "Grace".into();
    let sent: Value = serde_json::from_slice(&encode(1, chat::BotsSave::NAME, &input)).unwrap();
    let sent = &sent["params"];

    assert_eq!(sent["name"], "Grace");
    assert_eq!(sent["greeting"], "Hi");
    for field in ["tools", "memory", "tasks", "jarvis", "limits", "theme"] {
        assert_eq!(sent["config"][field], stored["config"][field], "{field}");
    }
    for derived in ["createdAt", "updatedAt", "running", "paused", "lastMessage"] {
        assert!(sent.get(derived).is_none(), "{derived} is not the app's to save");
    }
}

#[test]
fn unknown_fields_survive_a_save_of_the_agent_settings() {
    let stored = json!({"botYolo": true, "later": [1], "botTasks": {"model": "opus", "budget": 5}});
    let mut agents: settings::AgentSettings = serde_json::from_value(stored).unwrap();
    agents.yolo_disabled = true;
    let sent = serde_json::to_value(agents).unwrap();
    assert_eq!((&sent["botYolo"], &sent["yoloDisabled"]), (&json!(true), &json!(true)));
    assert_eq!(sent["later"], json!([1]));
    assert_eq!(sent["botTasks"], json!({"model": "opus", "budget": 5}));
}

#[test]
fn unknown_enum_values_round_trip() {
    let status: agents::Status = serde_json::from_value(json!("sleeping")).unwrap();
    assert_eq!(status, agents::Status::Other("sleeping".into()));
    assert_eq!(serde_json::to_value(&status).unwrap(), "sleeping");
    assert_eq!(
        serde_json::from_value::<agents::Status>(json!("needs-you")).unwrap(),
        agents::Status::NeedsYou
    );

    let part = json!({"type": "hologram", "status": "spinning", "text": "x"});
    let typed: chat::MsgPart = serde_json::from_value(part.clone()).unwrap();
    assert_eq!(typed.kind, chat::PartKind::Other("hologram".into()));
    assert_eq!(serde_json::to_value(typed).unwrap(), part);

    let effect: policy::Effect = serde_json::from_value(json!("cosmic")).unwrap();
    assert_eq!(effect.as_str(), "cosmic");
}

#[test]
fn unknown_agent_events_and_cards_keep_their_data() {
    let sent = json!({"id": 4, "sessionId": "t", "at": "2026-01-01T00:00:00Z", "kind": "dance", "text": "", "data": {"a": 1}});
    let event: agents::Event = serde_json::from_value(sent.clone()).unwrap();
    assert_eq!(event.body, EventBody::Other { kind: "dance".into(), data: json!({"a": 1}) });
    assert_eq!(serde_json::to_value(event).unwrap(), sent);

    let card = chat::ui::Card::parse("globe", r#"{"a":1}"#).unwrap();
    assert_eq!(card, chat::ui::Card::Other(json!({"a": 1})));
    let odd = chat::ui::Card::parse("math", r#"{"steps":"none"}"#).unwrap();
    assert_eq!(odd, chat::ui::Card::Other(json!({"steps": "none"})), "still readable in the general card");
    assert!(chat::ui::Card::parse("math", "steps").is_err());
}

#[test]
fn an_agent_event_without_data_is_not_lost() {
    let event = |kind: &str, data: Value| {
        let sent = json!({"id": 1, "kind": kind, "text": "x", "data": data, "at": "2026-01-01T00:00:00Z"});
        serde_json::from_value::<agents::Event>(sent).unwrap().body
    };
    // Claude and Oh My Pi send messages without data; a terminal hook sends only the tool's name.
    assert_eq!(event("message", Value::Null), EventBody::Message(Default::default()));
    assert!(
        matches!(event("tool", json!({"tool": "Bash"})), EventBody::Tool(t) if t.name == "Bash" && t.id.is_empty())
    );
    assert!(matches!(event("exit", json!({"code": -1})), EventBody::Exit(e) if e.code == -1));
    // One odd event must not hide the whole transcript.
    assert!(matches!(event("exit", json!("gone")), EventBody::Other { kind, .. } if kind == "exit"));
}

#[test]
fn times_are_compared_as_moments() {
    let time = |text: &str| serde_json::from_value::<Time>(json!(text)).unwrap();
    // Go leaves out trailing zeros and writes the local offset, so the text does not sort.
    assert!(time("2026-12-10T14:00:00.1Z") > time("2026-12-10T14:00:00.0999999Z"));
    assert!(time("2026-12-10T14:00:00Z") < time("2026-12-10T14:00:00.0000001Z"));
    assert_eq!(time("2026-12-10T14:00:00.5+01:00"), time("2026-12-10T13:00:00.5Z"));
    assert_eq!(time("2026-10-24T23:30:00-03:30"), time("2026-10-25T03:00:00Z"));
    assert_eq!(time("2026-01-01T00:00:00.123Z").unix_ms(), 1767225600123);
    assert_eq!(time("1969-12-31T23:59:59.999Z").unix_ms(), -1);
    assert_eq!(time("2028-02-29T12:00:00Z").unix_ms(), 1835438400000);

    assert!(time("0001-01-01T00:00:00Z").is_unset() && Time::default().is_unset());
    assert!(!time("2026-01-01T00:00:00Z").is_unset());
    for text in [
        "0001-01-01T00:00:00Z",
        "2026-12-31T23:59:59.1234567Z",
        "2000-02-29T00:00:00Z",
        "1900-03-01T01:02:03Z",
        "2026-01-01T00:00:00.000000001Z",
    ] {
        assert_eq!(serde_json::to_value(time(text)).unwrap(), text);
    }
    for bad in [
        "",
        "yesterday",
        "2026-12-10",
        "2026-12-10T14:00:00",
        "2026-13-10T14:00:00Z",
        "2026-02-30T14:00:00Z",
        "2026-12-10T25:00:00Z",
        "2026-12-10T14:00:00.Z",
        "2026-12-10T14:00:00+1",
        "2026-12-10T14:00:00Zé",
        "+026-12-10T14:00:00Z",
        "é026-12-10T14:00:00Z",
    ] {
        assert!(serde_json::from_value::<Time>(json!(bad)).is_err(), "{bad}");
    }
}

#[test]
fn secrets_are_sent_but_never_printed() {
    let hello = daemon::HelloParams::new("s3cret", "companion 0.1");
    assert_eq!((hello.min_version, hello.version), (PROTOCOL_VERSION, PROTOCOL_VERSION));
    assert_eq!(serde_json::to_value(&hello).unwrap()["token"], "s3cret");
    let connect = llm::ConnectRequest { id: "openai".into(), api_key: "s3cret".into() };
    assert_eq!(serde_json::to_value(&connect).unwrap()["apiKey"], "s3cret");
    let answer = agents::Answer { question_id: "q".into(), values: vec!["s3cret".into()] };
    assert_eq!(serde_json::to_value(&answer).unwrap()["values"], json!(["s3cret"]));
    let finish = llm::AuthFinish { code: "s3cret".into() };
    assert_eq!(serde_json::to_value(&finish).unwrap()["code"], "s3cret");
    let ntfy = notifications::NtfyUpdate { token: Some("s3cret".into()), ..Default::default() };
    assert_eq!(serde_json::to_value(&ntfy).unwrap()["token"], "s3cret");
    let push: notifications::Ntfy = serde_json::from_value(json!({"topic": "s3cret"})).unwrap();
    assert_eq!(serde_json::to_value(&push).unwrap()["topic"], "s3cret");
    let changed = json!({"key": "owner.phone", "value": {"number": "s3cret"}});
    let setting = DaemonEvent::parse("settings.changed", changed.clone()).unwrap();
    let DaemonEvent::SettingsChanged(sent) = &setting else { panic!() };
    assert_eq!(serde_json::to_value(sent).unwrap(), changed);
    assert!(format!("{setting:?}").contains("owner.phone"), "the key says which setting it was");
    for printed in [
        format!("{push:?}"),
        format!("{setting:?}"),
        format!("{hello:?}"),
        format!("{connect:?}"),
        format!("{answer:?}"),
        format!("{finish:?}"),
        format!("{ntfy:?}"),
    ] {
        assert!(!printed.contains("s3cret"), "{printed}");
    }
}

#[test]
fn calls_that_wait_for_a_person_get_longer() {
    const LONG: Duration = Duration::from_secs(16 * 60);
    assert_eq!(chat::BotsList::TIMEOUT, Duration::from_secs(30));
    assert_eq!(agents::List::TIMEOUT, Duration::from_secs(30));
    for long in [
        agents::Start::TIMEOUT,
        agents::Restart::TIMEOUT,
        agents::SendMessage::TIMEOUT,
        agents::Check::TIMEOUT,
        agents::Review::TIMEOUT,
        agents::Publish::TIMEOUT,
        llm::CliInstall::TIMEOUT,
        llm::CliLogin::TIMEOUT,
    ] {
        assert_eq!(long, LONG);
    }
}

#[test]
fn an_error_can_be_made_by_the_client() {
    let error = RpcError::new("disconnected", "The service stopped.");
    assert!(error.is("disconnected"));
    assert_eq!(error.to_string(), "The service stopped.");
}
