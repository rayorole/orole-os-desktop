//! The JSON that the Go daemon writes must pass through the Rust types unchanged.

use std::{collections::BTreeMap, fs, path::PathBuf};

use companion_protocol::{
    DaemonEvent, Id, Method,
    agents::{self, EventBody},
    automations, chat, daemon, llm, notifications, policy, projects, sandbox, search, settings,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};

type Pass = fn(Value) -> Value;

fn pass<T: DeserializeOwned + Serialize>(sample: Value) -> Value {
    let value: T = serde_json::from_value(sample)
        .unwrap_or_else(|e| panic!("{} does not decode: {e}", std::any::type_name::<T>()));
    serde_json::to_value(value).unwrap()
}

fn read(path: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path);
    serde_json::from_slice(&fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap()
}

fn entries(value: &Value) -> impl Iterator<Item = (&String, &Value)> {
    value.as_object().expect("an object").iter()
}

/// Equal JSON, except that Go's nil lists, maps and bytes come back empty and 1 equals 1.0.
fn check(at: &str, want: &Value, got: &Value) {
    match (want, got) {
        (Value::Null, Value::Array(a)) if a.is_empty() => {}
        (Value::Null, Value::Object(o)) if o.is_empty() => {}
        (Value::Null, Value::String(bytes)) if bytes.is_empty() => {}
        (Value::Number(a), Value::Number(b)) => assert_eq!(a.as_f64(), b.as_f64(), "{at}"),
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{at}");
            a.iter().zip(b).enumerate().for_each(|(i, (a, b))| check(&format!("{at}[{i}]"), a, b));
        }
        (Value::Object(a), Value::Object(b)) => {
            if let Some(extra) = b.keys().find(|key| !a.contains_key(*key)) {
                panic!("{at}.{extra} was added");
            }
            for (key, a) in a {
                let b = b.get(key).unwrap_or_else(|| panic!("{at}.{key} was lost"));
                check(&format!("{at}.{key}"), a, b);
            }
        }
        _ => assert_eq!(want, got, "{at}"),
    }
}

fn check_all(name: &str, pass: Pass, samples: &Value) {
    for (key, sample) in entries(samples) {
        check(&format!("{name}.{key}"), sample, &pass(sample.clone()));
    }
}

#[test]
fn every_fixture_passes_through_its_type() {
    let types: BTreeMap<&str, Pass> = BTreeMap::from([
        ("agents.Event", pass::<agents::Event> as Pass),
        ("agents.LaunchOptions", pass::<agents::LaunchOptions>),
        ("agents.Session", pass::<agents::Session>),
        ("agents.SessionDelta", pass::<agents::SessionDelta>),
        ("api.Health", pass::<daemon::Health>),
        ("automations.Approval", pass::<automations::Approval>),
        ("chat.Attachment", pass::<chat::Attachment>),
        ("chat.AttachmentData", pass::<chat::AttachmentData>),
        ("chat.AttachmentUpload", pass::<Id>),
        ("chat.AutomationSignal", pass::<chat::AutomationSignal>),
        ("chat.Bot", pass::<chat::Bot>),
        ("chat.BotChange", pass::<chat::BotChange>),
        ("chat.BotExport", pass::<chat::BotExport>),
        ("chat.BotInput", pass::<chat::BotInput>),
        ("chat.KnowledgeFile", pass::<chat::KnowledgeFile>),
        ("chat.MemoryChange", pass::<chat::MemoryChange>),
        ("chat.MemoryEntry", pass::<chat::MemoryEntry>),
        ("chat.MemoryScope", pass::<chat::MemoryScope>),
        ("chat.Message", pass::<chat::Message>),
        ("chat.MessageDelta", pass::<chat::MessageDelta>),
        ("chat.MessageHit", pass::<chat::MessageHit>),
        ("chat.MessagePage", pass::<chat::MessagePage>),
        ("chat.MessageWindow", pass::<chat::MessageWindow>),
        ("chat.MsgPart", pass::<chat::MsgPart>),
        ("chat.RunState", pass::<chat::RunState>),
        ("chat.SkillProposal", pass::<chat::SkillProposal>),
        ("chat.ToolInfo", pass::<chat::ToolInfo>),
        ("daemon.agentSettings", pass::<settings::AgentSettings>),
        ("ipc.HelloParams", pass::<daemon::HelloParams>),
        ("ipc.HelloResult", pass::<daemon::HelloResult>),
        ("llm.Defaults", pass::<llm::Defaults>),
        ("llm.Model", pass::<llm::Model>),
        ("llm.ProviderStatus", pass::<llm::ProviderStatus>),
        ("policy.Pending", pass::<policy::Pending>),
        ("projects.Project", pass::<projects::Project>),
        ("projects.Worktree", pass::<projects::Worktree>),
        ("sandbox.HandoffState", pass::<sandbox::Handoff>),
        ("search.Response", pass::<search::Response>),
        ("settings", pass::<settings::Settings>),
    ]);
    // The first three have their own test below; endpoints is for the client crate.
    let elsewhere = ["chat.ui", "params", "events", "endpoints"];
    let mut seen = 0;
    for file in fs::read_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")).unwrap() {
        let name = file.unwrap().file_name().into_string().unwrap();
        let name = name.strip_suffix(".json").expect("a JSON file");
        if elsewhere.contains(&name) {
            continue;
        }
        let pass = types.get(name).unwrap_or_else(|| panic!("no type for the fixture {name}"));
        check_all(name, *pass, &read(&format!("../../fixtures/{name}.json")));
        seen += 1;
    }
    assert!(seen > 30, "only {seen} fixtures found");
}

/// A type that keeps unknown fields passes the test above even when a field has the wrong name.
#[test]
fn every_kept_field_is_typed() {
    fn samples<T: DeserializeOwned>(name: &str) -> Vec<(String, T)> {
        entries(&read(&format!("../../fixtures/{name}.json")))
            .map(|(key, sample)| (format!("{name}.{key}"), serde_json::from_value(sample.clone()).unwrap()))
            .collect()
    }
    fn none(at: &str, extra: &Map<String, Value>) {
        assert!(extra.is_empty(), "{at} has fields without a type: {extra:?}");
    }
    fn config(at: &str, config: &chat::BotConfig) {
        none(&format!("{at}.config"), &config.extra);
        config.tools.iter().for_each(|tool| none(&format!("{at}.config.tools"), &tool.extra));
        config.memory.iter().for_each(|access| none(&format!("{at}.config.memory"), &access.extra));
        none(&format!("{at}.config.limits"), &config.limits.extra);
        none(&format!("{at}.config.tasks"), &config.tasks.extra);
        none(&format!("{at}.config.jarvis"), &config.jarvis.extra);
    }
    for (at, bot) in samples::<chat::Bot>("chat.Bot") {
        none(&at, &bot.extra);
        config(&at, &bot.config);
    }
    let exported =
        samples::<chat::BotExport>("chat.BotExport").into_iter().map(|(at, export)| (at, export.bot));
    for (at, bot) in samples::<chat::BotInput>("chat.BotInput").into_iter().chain(exported) {
        none(&at, &bot.extra);
        config(&at, &bot.config);
    }
    for (at, agents) in samples::<settings::AgentSettings>("daemon.agentSettings") {
        none(&at, &agents.extra);
        none(&format!("{at}.botTasks"), &agents.bot_tasks.extra);
    }
}

/// Types without a fixture of their own: `samples.json` was written once by encoding the Go types.
#[test]
fn other_go_types_pass_through() {
    let types: BTreeMap<&str, Pass> = BTreeMap::from([
        ("agents.Artifact", pass::<agents::Artifact> as Pass),
        ("agents.Attachment", pass::<agents::Attachment>),
        ("agents.Detection", pass::<agents::Detection>),
        ("agents.PublishSpec", pass::<agents::PublishSpec>),
        ("agents.ReviewDiff", pass::<agents::ReviewDiff>),
        ("agents.TaskFilePreview", pass::<agents::TaskFile>),
        ("agents.UploadAttachmentSpec", pass::<agents::AttachmentUpload>),
        ("cliruntime.Status", pass::<llm::CliStatus>),
        ("daemon.NotificationEvent", pass::<notifications::Change>),
        ("daemon.NotificationList", pass::<notifications::Page>),
        ("llm.AuthFinish", pass::<llm::AuthFinish>),
        ("llm.AuthStart", pass::<llm::AuthStart>),
        ("llm.ConnectRequest", pass::<llm::ConnectRequest>),
        ("notifications.ListOptions", pass::<notifications::ListRequest>),
        ("notifications.NtfyTestResult", pass::<notifications::NtfyTestResult>),
        ("notifications.NtfyUpdate", pass::<notifications::NtfyUpdate>),
        ("notifications.NtfyView", pass::<notifications::Ntfy>),
        ("notifications.Prefs", pass::<notifications::Prefs>),
        ("notifications.Result", pass::<notifications::TestResult>),
        ("policy.Rule", pass::<policy::Rule>),
        ("sandbox.Status", pass::<sandbox::Status>),
    ]);
    for (name, samples) in entries(&read("tests/samples.json")) {
        check_all(name, types[name.as_str()], samples);
    }
}

#[test]
fn every_agent_event_kind_is_typed() {
    for (kind, sample) in entries(&read("../../fixtures/agents.Event.json")) {
        let event: agents::Event = serde_json::from_value(sample.clone()).unwrap();
        assert!(!matches!(event.body, EventBody::Other { .. }), "{kind}");
        assert_eq!(event.body.kind(), kind);
    }
}

#[test]
fn every_ui_card_is_typed() {
    for (kind, sample) in entries(&read("../../fixtures/chat.ui.json")) {
        let card = chat::ui::Card::parse(kind, &sample.to_string()).unwrap();
        assert!(!matches!(card, chat::ui::Card::Other(_)), "{kind}");
        check(kind, sample, &serde_json::to_value(card).unwrap());
    }
}

#[test]
fn every_event_topic_is_typed() {
    let mut events = read("../../fixtures/events.json");
    let samples = read("tests/samples.json");
    events["notifications.changed"] = samples["daemon.NotificationEvent"]["full"].clone();
    events["sandbox.status"] = samples["sandbox.Status"]["full"].clone();
    for (topic, data) in entries(&events) {
        let got = match DaemonEvent::parse(topic, data.clone()).unwrap() {
            DaemonEvent::ChatMessage(m) | DaemonEvent::CallMessage(m) => json!(m),
            DaemonEvent::ChatDelta(d) | DaemonEvent::CallDelta(d) => json!(d),
            DaemonEvent::ChatRun(r) => json!(r),
            DaemonEvent::ChatBot(b) => json!(b),
            DaemonEvent::ChatMemory(m) => json!(m),
            DaemonEvent::AgentUpdated(s) => json!(s),
            DaemonEvent::AgentDelta(d) => json!(d),
            DaemonEvent::AgentEvent(e) => json!(e),
            DaemonEvent::AgentRemoved(id) | DaemonEvent::PolicyResolved(id) => json!(id),
            DaemonEvent::ProjectsChanged(p) | DaemonEvent::WorktreesChanged(p) => json!(p),
            DaemonEvent::PolicyPending(p) => json!(p),
            DaemonEvent::SettingsChanged(s) => json!(s),
            DaemonEvent::LlmChanged(c) => json!(c),
            DaemonEvent::NotificationsChanged(n) => json!(n),
            DaemonEvent::AutomationRun(r) => json!(r),
            DaemonEvent::SandboxStatus(s) => json!(s),
            DaemonEvent::SandboxHandoff(h) => json!(h),
            DaemonEvent::Unknown { topic } => panic!("{topic} has no type"),
        };
        check(topic, data, &got);
    }
}

fn params<M: Method<Params: DeserializeOwned>>(_: M) -> (&'static str, Pass) {
    (M::NAME, pass::<M::Params>)
}

fn methods() -> BTreeMap<&'static str, Pass> {
    let all = vec![
        params(agents::AnswerInput),
        params(agents::Approve),
        params(agents::ArtifactRead),
        params(agents::AttachmentsDiscard),
        params(agents::AttachmentsUpload),
        params(agents::Check),
        params(agents::Detect),
        params(agents::Diff),
        params(agents::Events),
        params(agents::Get),
        params(agents::List),
        params(agents::Options),
        params(agents::Publish),
        params(agents::QueueCancel),
        params(agents::QueueResume),
        params(agents::Remove),
        params(agents::Rename),
        params(agents::Restart),
        params(agents::Review),
        params(agents::SendMessage),
        params(agents::SetPermissionMode),
        params(agents::SetPinned),
        params(agents::Start),
        params(agents::Stop),
        params(agents::TaskFileRead),
        params(agents::Transcript),
        params(automations::ApprovalsList),
        params(automations::Approve),
        params(chat::AttachmentsBegin),
        params(chat::AttachmentsChunk),
        params(chat::AttachmentsCommit),
        params(chat::AttachmentsDiscard),
        params(chat::AttachmentsRead),
        params(chat::BotsArchive),
        params(chat::BotsArchived),
        params(chat::BotsExport),
        params(chat::BotsGet),
        params(chat::BotsImport),
        params(chat::BotsList),
        params(chat::BotsPin),
        params(chat::BotsRestore),
        params(chat::BotsSave),
        params(chat::Cancel),
        params(chat::Clear),
        params(chat::DraftSend),
        params(chat::KnowledgeAdd),
        params(chat::KnowledgeList),
        params(chat::KnowledgeRemove),
        params(chat::MemoryEntriesDelete),
        params(chat::MemoryEntriesList),
        params(chat::MemoryEntriesSave),
        params(chat::MemoryPendingResolve),
        params(chat::MemoryScopesCreate),
        params(chat::MemoryScopesDelete),
        params(chat::MemoryScopesList),
        params(chat::MessagesAround),
        params(chat::MessagesList),
        params(chat::MessagesSearch),
        params(chat::QueueCancel),
        params(chat::QueuePause),
        params(chat::QueueResume),
        params(chat::Regenerate),
        params(chat::Send),
        params(chat::SignalsDelete),
        params(chat::SignalsList),
        params(chat::SkillsPendingGet),
        params(chat::SkillsPendingResolve),
        params(chat::ToolsList),
        params(daemon::HealthGet),
        params(daemon::Shutdown),
        params(llm::CliInstall),
        params(llm::CliList),
        params(llm::CliLogin),
        params(llm::CliLogout),
        params(llm::DefaultsGet),
        params(llm::DefaultsSet),
        params(llm::Models),
        params(llm::OpenrouterAuthFinish),
        params(llm::OpenrouterAuthStart),
        params(llm::ProvidersConnect),
        params(llm::ProvidersDisconnect),
        params(llm::ProvidersList),
        params(llm::ProvidersTest),
        params(notifications::List),
        params(notifications::MarkRead),
        params(notifications::NtfyGet),
        params(notifications::NtfySet),
        params(notifications::NtfyTest),
        params(notifications::PrefsGet),
        params(notifications::PrefsSet),
        params(notifications::Test),
        params(policy::PendingList),
        params(policy::Resolve),
        params(policy::RulesAdd),
        params(policy::RulesDelete),
        params(policy::RulesList),
        params(projects::Add),
        params(projects::Create),
        params(projects::List),
        params(projects::Open),
        params(projects::Remove),
        params(projects::SetWorktreeRoot),
        params(projects::WorktreesCreate),
        params(projects::WorktreesList),
        params(projects::WorktreesRemove),
        params(projects::WorktreesStatus),
        params(sandbox::HandoffGet),
        params(sandbox::StatusGet),
        params(search::Providers),
        params(search::Query),
        params(settings::List),
        params(settings::Set),
    ];
    let count = all.len();
    let by_name = BTreeMap::from_iter(all);
    assert_eq!(by_name.len(), count, "two methods have the same name");
    by_name
}

#[test]
fn every_params_fixture_passes_through_its_method() {
    let methods = methods();
    for (name, samples) in entries(&read("../../fixtures/params.json")) {
        let pass = methods.get(name.as_str()).unwrap_or_else(|| panic!("no method {name}"));
        check_all(name, *pass, samples);
    }
}

/// Parameters of methods without a fixture: the field names of the handlers in `internal/daemon`.
#[test]
fn other_params_pass_through() {
    let methods = methods();
    for (name, sample) in [
        ("agents.artifact", json!({"id": "t", "path": "p"})),
        ("agents.cancelQueuedPrompt", json!({"id": "t", "queueId": "q"})),
        ("agents.check", json!({"id": "t", "command": "bun test"})),
        ("agents.detect", json!({"refresh": true})),
        ("agents.diff", json!({"id": "t"})),
        ("agents.discardAttachment", json!({"id": "a"})),
        (
            "agents.publish",
            json!({"id": "t", "spec": read("tests/samples.json")["agents.PublishSpec"]["full"]}),
        ),
        ("agents.restart", json!({"id": "t", "fresh": true, "prompt": "again"})),
        ("agents.resumeQueue", json!({"id": "t"})),
        ("agents.review", json!({"id": "t", "decision": "send-back", "note": "n"})),
        ("agents.setPermissionMode", json!({"id": "t", "mode": "yolo", "confirmYolo": true})),
        ("agents.taskFile", json!({"id": "t", "path": "p"})),
        ("chat.bots.archived", json!({})),
        ("chat.bots.restore", json!({"id": "b"})),
        ("chat.messages.around", json!({"botId": "b", "messageId": "m", "limit": 50})),
        ("chat.messages.search", json!({"query": "q", "botId": "b", "limit": 20})),
        ("chat.messages.search", json!({"query": "q", "limit": 20})),
        ("cli.providers.install", json!({"id": "claude"})),
        ("cli.providers.list", json!({})),
        ("cli.providers.login", json!({"id": "claude"})),
        ("cli.providers.logout", json!({"id": "claude"})),
        ("llm.openrouter.auth.start", json!({})),
        ("llm.providers.disconnect", json!({"id": "openai"})),
        ("llm.providers.test", json!({"id": "openai"})),
        ("notifications.markRead", json!({"ids": ["n"], "all": true})),
        ("policy.rules.delete", json!({"id": 4})),
        ("sandbox.status", json!({"botId": "b"})),
        ("worktrees.create", json!({"projectId": "p", "name": "n", "baseRef": "main"})),
        ("worktrees.remove", json!({"id": "w", "force": true})),
        ("worktrees.status", json!({"projectId": "p"})),
    ] {
        check(name, &sample, &methods[name](sample.clone()));
    }
}

#[test]
fn every_method_is_registered_in_the_daemon() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../internal/daemon");
    let source: String = fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.to_str().is_some_and(|p| p.ends_with(".go") && !p.ends_with("_test.go")))
        .map(|p| fs::read_to_string(p).unwrap())
        .collect();
    for name in methods().keys() {
        assert!(source.contains(&format!("handle(d, \"{name}\"")), "the daemon has no method {name}");
    }
}

#[test]
fn search_and_restore_results_decode() {
    let bot: chat::Bot = serde_json::from_value(json!({"id": "b", "paused": true})).unwrap();
    assert!(bot.paused);
    let hits = chat::MessagesSearch::decode(json!([{
        "botId": "b", "messageId": "m", "seq": 7, "role": "assistant", "author": "bot:b",
        "at": 1767225600123_i64, "snippet": "the cookie path"
    }]))
    .unwrap();
    assert_eq!((hits[0].message_id.as_str(), hits[0].at), ("m", 1767225600123));
    let page =
        chat::MessagesAround::decode(json!({"messages": null, "hasMore": true, "hasNewer": true})).unwrap();
    assert!(page.messages.is_empty() && page.has_more && page.has_newer);
    let change: chat::BotChange = serde_json::from_value(json!({"id": "b", "action": "restored"})).unwrap();
    assert_eq!(change.action, chat::BotAction::Restored);
}
