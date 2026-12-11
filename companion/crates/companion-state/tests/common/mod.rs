#![allow(dead_code)]

use companion_protocol::{
    DaemonEvent, Id, Time,
    agents::{Event, EventBody, PermissionRequest, Session, Status},
    chat::{
        Bot, BotAction, BotChange, Message, MessagePreview, MessageStatus, MsgPart, PartKind, Role, RunState,
    },
    policy::Pending,
    projects::Project,
};
use companion_state::{Changes, Row, Sidebar, Snapshot, Store, Target};

/// A moment in January 2026.
pub fn time(day: u32, second: u32) -> Time {
    let (hour, minute, second) = (second / 3600, second / 60 % 60, second % 60);
    Time::try_from(format!("2026-01-{day:02}T{hour:02}:{minute:02}:{second:02}Z")).unwrap()
}

pub fn ms(day: u32, second: u32) -> i64 {
    time(day, second).unix_ms()
}

/// The clock of most tests.
pub const DAY: u32 = 20;

pub fn now() -> i64 {
    ms(DAY, 0)
}

pub fn bot(id: &str) -> Bot {
    Bot { id: id.into(), name: id.to_uppercase(), created_at: ms(1, 0), ..Bot::default() }
}

/// A bot whose last message is an answer.
pub fn answered(id: &str, at: i64) -> Bot {
    let last = MessagePreview { role: Role::Assistant, text: "Hi".into(), at, awaiting: false };
    Bot { last_message: Some(last), ..bot(id) }
}

pub fn task(id: &str, status: Status, at: Time) -> Session {
    Session {
        id: id.into(),
        title: id.into(),
        project_id: "web".into(),
        project: "C:/code/web".into(),
        machine: "local".into(),
        status,
        started_at: at,
        updated_at: at,
        ..Session::default()
    }
}

pub fn project(id: &str) -> Project {
    Project {
        id: id.into(),
        name: id.into(),
        path: format!("C:\\code\\{id}"),
        machine_id: "local".into(),
        ..Project::default()
    }
}

pub fn message(bot: &str, seq: i64, role: Role, text: &str) -> Message {
    let author = if role == Role::User { "user".into() } else { format!("bot:{bot}") };
    Message {
        id: format!("m{seq}"),
        bot_id: bot.into(),
        seq,
        role,
        author,
        parts: vec![MsgPart { kind: PartKind::Text, text: text.into(), ..MsgPart::default() }],
        status: MessageStatus::Complete,
        created_at: now() + seq * 1000,
        finished_at: now() + seq * 1000 + 500,
        ..Message::default()
    }
}

pub fn pending(id: &str, actor: &str) -> Pending {
    Pending {
        id: id.into(),
        actor: actor.into(),
        action: "mail.send".into(),
        resource: "mail/1".into(),
        created_at: now(),
        expires_at: now() + 300_000,
        ..Pending::default()
    }
}

pub fn permission(id: &str) -> PermissionRequest {
    PermissionRequest {
        id: id.into(),
        tool: "Bash".into(),
        summary: "bun test".into(),
        ..PermissionRequest::default()
    }
}

pub fn run(bot: &str, running: bool) -> DaemonEvent {
    DaemonEvent::ChatRun(RunState { bot_id: bot.into(), running, ..RunState::default() })
}

pub fn said(message: Message) -> DaemonEvent {
    DaemonEvent::ChatMessage(Box::new(message))
}

pub fn updated(task: Session) -> DaemonEvent {
    DaemonEvent::AgentUpdated(Box::new(task))
}

pub fn removed(id: &str) -> DaemonEvent {
    DaemonEvent::AgentRemoved(Id::new(id))
}

pub fn changed(bot: &str, action: BotAction) -> DaemonEvent {
    DaemonEvent::ChatBot(BotChange { id: bot.into(), action })
}

pub fn happened(task: &str, id: i64, text: &str, body: EventBody) -> Event {
    Event { id, session_id: task.into(), at: time(DAY, 0), text: text.into(), body }
}

/// Everything there is, as it is fetched after a connect.
pub fn all(store: &Store, bots: Vec<Bot>, tasks: Vec<Session>, projects: Vec<Project>) -> Snapshot {
    Snapshot {
        since: store.revision(),
        bots: Some(bots),
        tasks: Some(tasks),
        projects: Some(projects),
        pending: Some(vec![]),
        approvals: Some(vec![]),
        handoffs: Some(vec![]),
        settings: Some(Default::default()),
    }
}

/// A store that was first started on the first of January, so that everything later can be new.
pub fn store(bots: Vec<Bot>, tasks: Vec<Session>) -> Store {
    let mut store = Store::default();
    store.load(Snapshot { settings: Some(Default::default()), ..Snapshot::default() }, ms(1, 0));
    let mut snapshot = all(&store, bots, tasks, vec![project("web")]);
    snapshot.settings = None;
    store.load(snapshot, now());
    assert_eq!(store.stale(), Changes::empty());
    store
}

pub fn sidebar(store: &Store) -> Sidebar {
    store.sidebar(now(), false)
}

pub fn ids(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|row| row.target.id()).collect()
}

/// The ids of the only project's tasks.
pub fn task_ids(sidebar: &Sidebar) -> Vec<&str> {
    sidebar.projects.iter().flat_map(|group| ids(&group.rows)).collect()
}

pub fn mark(store: &Store, target: &Target) -> companion_state::Mark {
    let sidebar = store.sidebar(now(), true);
    let mut rows = sidebar.bots.iter().chain(sidebar.projects.iter().flat_map(|group| &group.rows));
    rows.find(|row| row.target == *target).expect("a row").mark
}

pub fn bot_target(id: &str) -> Target {
    Target::Bot(id.into())
}

pub fn task_target(id: &str) -> Target {
    Target::Task(id.into())
}
