//! The one list of what waits for the owner (design 7.1).

mod common;

use common::*;
use companion_protocol::{
    DaemonEvent, Id,
    agents::{PermissionRequest, Question, QuestionRequest, Session, Status},
    automations::{Approval, Run, RunStatus},
    chat::{Bot, BotAction, Message, MessagePreview, MessageStatus, MsgPart, PartKind, Role},
    policy::{Pending, PendingItems},
    sandbox::Handoff,
};
use companion_state::{Changes, NeedKind, Snapshot, Store};

fn asks(items: Vec<Pending>) -> DaemonEvent {
    DaemonEvent::PolicyPending(PendingItems { items })
}

fn approval(run: &str) -> Approval {
    Approval {
        run_id: run.into(),
        step_id: "ok".into(),
        name: "Weekly".into(),
        message: "Send it?".into(),
        expires_at: 0,
    }
}

fn automation(run: &str, status: RunStatus) -> DaemonEvent {
    DaemonEvent::AutomationRun(Box::new(Run { id: run.into(), status, ..Run::default() }))
}

fn approvals(since: u64, list: Vec<Approval>) -> Snapshot {
    Snapshot { since, approvals: Some(list), ..Snapshot::default() }
}

fn handoff(bot: &str, pending: bool) -> DaemonEvent {
    let since = if pending { now() - 5 } else { 0 };
    DaemonEvent::SandboxHandoff(Handoff {
        bot_id: bot.into(),
        pending,
        reason: "Sign in\nplease".into(),
        since,
    })
}

fn question(seq: i64) -> Message {
    let part =
        MsgPart { kind: PartKind::Question, text: "Which\nday suits you?".into(), ..MsgPart::default() };
    let mut message = message("b", seq, Role::Assistant, "Planning.");
    message.parts.push(part);
    message
}

fn kinds(store: &Store) -> Vec<&NeedKind> {
    store.needs().iter().map(|need| &need.kind).collect()
}

#[test]
fn every_source_is_in_the_one_list_oldest_first() {
    let question_of_task = QuestionRequest {
        id: "q".into(),
        questions: vec![Question { prompt: "Which port?".into(), ..Question::default() }],
        at: time(19, 2),
        expires_at: Some(time(19, 9)),
    };
    let mut t = task("t", Status::NeedsYou, time(19, 0));
    t.pending = vec![PermissionRequest { at: time(19, 1), ..permission("p") }];
    t.questions = vec![question_of_task];
    let mut store = store(vec![bot("b")], vec![t]);
    store.load(approvals(store.revision(), vec![approval("r")]), ms(19, 3));
    store.apply(handoff("b", true), now());
    store.apply(asks(vec![Pending { detail: "To: Ann\nHi".into(), ..pending("x", "bot:b") }]), now());
    store.apply(said(question(1)), now());

    let needs = store.needs();
    let texts: Vec<_> = needs.iter().map(|need| need.text.as_str()).collect();
    assert_eq!(
        texts,
        ["Bash: bun test", "Which port?", "Send it?", "Sign in please", "To: Ann", "Which day suits you?"]
    );
    assert_eq!(needs[0].kind, NeedKind::Approval { request: "p".into() });
    assert_eq!(needs[1].kind, NeedKind::Question { request: "q".into() });
    assert_eq!(needs[2].kind, NeedKind::Automation { run: "r".into(), step: "ok".into() });
    assert_eq!(needs[3].kind, NeedKind::Takeover);
    assert_eq!(needs[4].kind, NeedKind::Permission { request: "x".into() });
    assert_eq!(needs[5].kind, NeedKind::BotQuestion);
    let targets: Vec<_> = needs.iter().map(|need| need.target.clone()).collect();
    let (t, b) = (Some(task_target("t")), Some(bot_target("b")));
    assert_eq!(targets, [t.clone(), t, None, b.clone(), b.clone(), b]);
    assert_eq!((needs[1].at_ms, needs[1].expires_ms), (ms(19, 2), Some(ms(19, 9))));
    assert_eq!((needs[2].at_ms, needs[2].expires_ms), (ms(19, 3), None));
    assert_eq!(needs[4].expires_ms, Some(now() + 300_000));
}

#[test]
fn same_request_is_counted_once() {
    let mut waiting = task("t", Status::NeedsYou, time(19, 0));
    waiting.pending = vec![permission("p")];
    waiting.owner = "bot:b".into();
    let mut store = store(vec![bot("b")], vec![waiting.clone()]);
    let since = store.revision();

    // Its status, its request and the bot that started it are one need, of the task.
    assert_eq!(store.needs().len(), 1);
    assert_eq!(store.needs()[0].target, Some(task_target("t")));
    assert!(!store.apply(updated(waiting), now()).contains(Changes::NEEDS));

    // The list of requests comes whole with every change, and once more by a fetch.
    store.apply(asks(vec![pending("x", "bot:b")]), now());
    assert!(!store.apply(asks(vec![pending("x", "bot:b")]), now()).contains(Changes::NEEDS));
    let fetched = Snapshot { since, pending: Some(vec![pending("x", "bot:b")]), ..Snapshot::default() };
    store.load(fetched, now());
    assert_eq!(store.needs().len(), 2);

    // Two agents may number their requests the same.
    let mut other = task("u", Status::NeedsYou, time(19, 0));
    other.pending = vec![permission("p")];
    store.apply(updated(other), now());
    let mut ids: Vec<_> = store.needs().iter().map(|need| need.id.clone()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 3);
}

#[test]
fn a_request_of_nobody_in_the_sidebar_has_no_target() {
    let mut store = store(vec![bot("b")], vec![]);
    let actors = ["user", "agent:external", "automation:1", "bot:archived", "plugin:x"];
    store.apply(asks(actors.iter().map(|actor| pending(actor, actor)).collect()), now());
    assert_eq!(store.needs().len(), actors.len());
    assert!(store.needs().iter().all(|need| need.target.is_none()));
    assert_eq!(store.needs()[0].text, "mail.send mail/1");
}

#[test]
fn an_answered_request_does_not_come_back_with_a_late_list() {
    let mut store = store(vec![bot("b")], vec![]);
    store.apply(asks(vec![pending("x", "bot:b"), pending("y", "bot:b")]), now());
    let since = store.revision();
    assert!(store.apply(DaemonEvent::PolicyResolved(Id::new("x")), now()).contains(Changes::NEEDS));
    assert_eq!(store.needs().len(), 1);
    // The daemon makes and sends its lists on several threads.
    store.apply(asks(vec![pending("x", "bot:b"), pending("y", "bot:b")]), now());
    assert_eq!(kinds(&store), [&NeedKind::Permission { request: "y".into() }]);
    let late = vec![pending("x", "bot:b")];
    store.load(Snapshot { since, pending: Some(late), ..Snapshot::default() }, now());
    assert_eq!(kinds(&store), [&NeedKind::Permission { request: "y".into() }]);
}

#[test]
fn requests_end_with_the_daemon_that_held_them() {
    let mut store = store(vec![bot("b")], vec![]);
    store.apply(asks(vec![pending("x", "bot:b")]), now());
    store.apply(handoff("b", true), now());
    store.link_lost();
    assert_eq!(store.needs().len(), 2);
    let snapshot = all(&store, vec![bot("b")], vec![], vec![]);
    assert!(store.load(snapshot, now()).contains(Changes::NEEDS));
    assert!(store.needs().is_empty());
}

#[test]
fn a_task_that_waits_without_a_request_still_needs_you() {
    let mut t = task("t", Status::NeedsYou, time(19, 0));
    t.activity = "Follow-up delivery is uncertain".into();
    let mut store = store(vec![], vec![t.clone()]);
    assert_eq!(kinds(&store), [&NeedKind::Attention]);
    assert_eq!(store.needs()[0].text, "Follow-up delivery is uncertain");
    let at = store.needs()[0].at_ms;
    t.updated_at = time(19, 30);
    assert!(!store.apply(updated(t.clone()), now()).contains(Changes::NEEDS));
    assert_eq!(store.needs()[0].at_ms, at);
    store.apply(updated(Session { status: Status::Working, updated_at: time(19, 40), ..t }), now());
    assert!(store.needs().is_empty());
}

#[test]
fn a_bots_question_waits_until_the_owner_writes() {
    let mut store = store(vec![bot("b")], vec![]);
    store.apply(run("b", true), now());
    store.apply(said(Message { status: MessageStatus::Running, ..question(1) }), now());
    assert!(store.needs().is_empty(), "the turn is not over");
    store.apply(said(question(1)), now());
    store.apply(run("b", false), now());
    assert_eq!(kinds(&store), [&NeedKind::BotQuestion]);
    // Looking is not answering.
    store.look(&bot_target("b"), now() + 60_000);
    assert_eq!(store.needs().len(), 1);
    store.apply(said(message("b", 2, Role::User, "Friday")), now());
    assert!(store.needs().is_empty());

    store.apply(said(question(3)), now());
    assert_eq!(store.needs().len(), 1);
    store.apply(changed("b", BotAction::Cleared), now());
    assert!(store.needs().is_empty());
}

#[test]
fn an_automation_that_waits_is_fetched_and_goes_when_it_runs_on() {
    let mut store = store(vec![], vec![]);
    store.apply(automation("r", RunStatus::WaitingApproval), now());
    assert_eq!(store.stale(), Changes::NEEDS);
    let since = store.revision();
    store.load(approvals(since, vec![approval("r")]), now());
    assert_eq!(store.stale(), Changes::empty());
    assert_eq!(store.needs().len(), 1);

    // The event comes with every step that is written down.
    store.apply(automation("r", RunStatus::WaitingApproval), now() + 9);
    assert_eq!(store.stale(), Changes::empty());
    store.load(approvals(store.revision(), vec![approval("r")]), now() + 99);
    assert_eq!(store.needs()[0].at_ms, now());

    store.apply(automation("r", RunStatus::Running), now());
    assert!(store.needs().is_empty());
}

#[test]
fn event_during_fetch_wins_over_fetched_approvals() {
    let mut store = store(vec![], vec![]);
    store.apply(automation("r", RunStatus::WaitingApproval), now());
    let since = store.revision();
    store.apply(automation("r", RunStatus::Canceled), now());
    store.load(approvals(since, vec![approval("r"), approval("other")]), now());
    assert_eq!(kinds(&store), [&NeedKind::Automation { run: "other".into(), step: "ok".into() }]);
}

#[test]
fn a_takeover_request_follows_the_last_event() {
    let mut store = store(vec![bot("b")], vec![]);
    let since = store.revision();
    store.apply(handoff("b", true), now());
    let none = vec![Handoff { bot_id: "b".into(), ..Handoff::default() }];
    store.load(Snapshot { since, handoffs: Some(none), ..Snapshot::default() }, now());
    assert_eq!(kinds(&store), [&NeedKind::Takeover]);
    assert_eq!(store.needs()[0].at_ms, now() - 5);
    store.apply(handoff("b", false), now());
    assert!(store.needs().is_empty());
}

#[test]
fn a_need_always_says_something() {
    let mut waiting = task("t", Status::NeedsYou, time(19, 0));
    waiting.questions = vec![QuestionRequest { id: "q".into(), ..QuestionRequest::default() }];
    waiting.pending = vec![PermissionRequest { id: "p".into(), ..PermissionRequest::default() }];
    let mut store = store(vec![bot("b")], vec![waiting, task("u", Status::NeedsYou, time(19, 0))]);
    let silent = Handoff { bot_id: "b".into(), pending: true, ..Handoff::default() };
    store.apply(DaemonEvent::SandboxHandoff(silent), now());
    store.load(
        approvals(store.revision(), vec![Approval { run_id: "r".into(), ..Approval::default() }]),
        now(),
    );
    assert_eq!(store.needs().len(), 5);
    assert!(store.needs().iter().all(|need| !need.text.is_empty()), "{:?}", store.needs());
}

#[test]
fn a_question_is_found_by_the_order_of_messages_and_not_by_the_clock() {
    // The clock of the computer is set back between the first message and the second.
    let back = |message: Message| Message { created_at: now() - 5_000, ..message };
    let mut asked = store(vec![bot("b")], vec![]);
    asked.apply(said(message("b", 1, Role::User, "plan it")), now());
    asked.apply(said(back(question(2))), now());
    assert_eq!(kinds(&asked), [&NeedKind::BotQuestion]);

    let mut answered = store(vec![bot("b")], vec![]);
    answered.apply(said(question(1)), now());
    answered.apply(said(back(message("b", 2, Role::User, "Friday"))), now());
    assert!(answered.needs().is_empty());
    // The question is sent again, as after a card in it was updated.
    answered.apply(said(question(1)), now());
    assert!(answered.needs().is_empty());

    // After a clear the numbers start again.
    answered.apply(said(message("b", 9, Role::User, "thanks")), now());
    answered.apply(changed("b", BotAction::Cleared), now());
    answered.apply(said(question(2)), now());
    assert_eq!(kinds(&answered), [&NeedKind::BotQuestion]);
}

#[test]
fn a_fetched_list_keeps_the_text_of_a_question() {
    let mut store = store(vec![bot("b")], vec![]);
    let mut asked = question(1);
    asked.parts[0].text = "a".repeat(170);
    store.apply(said(asked.clone()), now());
    let local = store.bot("b").unwrap().last_message.clone().unwrap();
    assert_eq!(local.text, format!("{}…", "a".repeat(159)), "as the daemon cuts it");

    let list = |at, text: &str| {
        let last = MessagePreview { at, text: text.into(), ..local.clone() };
        Some(vec![Bot { last_message: Some(last), ..bot("b") }])
    };
    let bots = list(asked.created_at, "the same message, cut in another way");
    store.load(Snapshot { since: store.revision(), bots, ..Snapshot::default() }, now());
    assert_eq!(store.needs()[0].text, "Which day suits you?");
    // Another question, of which only the list tells.
    let bots = list(asked.created_at + 9, "And which hour?");
    store.load(Snapshot { since: store.revision(), bots, ..Snapshot::default() }, now());
    assert_eq!(store.needs()[0].text, "And which hour?");
}
