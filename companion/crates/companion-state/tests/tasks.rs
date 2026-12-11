//! Tasks from full updates, deltas and their history.

mod common;

use common::*;
use companion_protocol::{
    DaemonEvent, Id,
    agents::{EventBody, QuestionRequest, Session, SessionDelta, Status, ToolCall, ToolStatus, TurnDone},
};
use companion_state::{Changes, Mark, Phase, Snapshot, Store};

fn delta(id: &str, second: u32, activity: &str) -> DaemonEvent {
    DaemonEvent::AgentDelta(Box::new(SessionDelta {
        id: id.into(),
        updated_at: time(DAY, second),
        activity: Some(activity.into()),
        files: Some(3),
        ..SessionDelta::default()
    }))
}

fn at(second: u32, status: Status) -> Session {
    Session { activity: "from the update".into(), ..task("t", status, time(DAY, second)) }
}

fn only_tasks(since: u64, tasks: Vec<Session>) -> Snapshot {
    Snapshot { since, tasks: Some(tasks), ..Snapshot::default() }
}

#[test]
fn full_update_older_than_delta_keeps_newer_fields() {
    let mut store = store(vec![], vec![at(10, Status::Working)]);
    store.apply(delta("t", 30, "newest"), now());
    // Published before the delta, arrived after it.
    store.apply(updated(Session { title: "Renamed".into(), ..at(20, Status::Done) }), now());

    let held = store.task("t").unwrap();
    assert_eq!((held.status.clone(), held.title.as_str()), (Status::Done, "Renamed"));
    assert_eq!((held.activity.as_str(), held.files), ("newest", 3));
    assert_eq!(held.updated_at, time(DAY, 30));

    // Older than the last full update: nothing in it is news.
    assert_eq!(store.apply(updated(at(15, Status::Working)), now()), Changes::empty());
    assert_eq!(store.task("t").unwrap().status, Status::Done);
    // Newer than everything: taken as it is.
    store.apply(updated(at(40, Status::Working)), now());
    assert_eq!(store.task("t").unwrap().activity, "from the update");
}

#[test]
fn an_old_or_unknown_delta_is_dropped() {
    let mut store = store(vec![], vec![at(10, Status::Working)]);
    assert_eq!(store.apply(delta("t", 5, "old"), now()), Changes::empty());
    assert_eq!(store.apply(delta("other", 50, "?"), now()), Changes::empty());
    assert_eq!(store.task("t").unwrap().activity, "from the update");
    assert!(store.task("other").is_none());
}

#[test]
fn a_delta_changes_only_the_fields_it_has() {
    let mut store = store(vec![], vec![Session { tail: "kept".into(), ..at(10, Status::Working) }]);
    assert_eq!(store.apply(delta("t", 11, ""), now()), Changes::TASKS);
    let held = store.task("t").unwrap();
    assert_eq!((held.activity.as_str(), held.tail.as_str()), ("", "kept"));
}

#[test]
fn event_during_fetch_wins_over_fetched_tasks() {
    let mut store = store(vec![], vec![at(10, Status::Working), task("removed", Status::Done, time(19, 0))]);
    let since = store.revision();
    store.apply(updated(at(20, Status::Done)), now());
    store.apply(updated(task("started", Status::Working, time(DAY, 21))), now());
    store.apply(removed("removed"), now());
    let fetched = vec![
        at(10, Status::Working),
        task("removed", Status::Done, time(19, 0)),
        task("only-listed", Status::Done, time(18, 0)),
    ];
    store.load(only_tasks(since, fetched), now());

    assert_eq!(store.task("t").unwrap().status, Status::Done);
    assert!(store.task("started").is_some() && store.task("only-listed").is_some());
    assert!(store.task("removed").is_none());
}

#[test]
fn a_later_fetch_replaces_everything() {
    let mut store = store(vec![], vec![at(30, Status::Working), task("gone", Status::Done, time(19, 0))]);
    // Even when the clock of the computer was set back.
    store.load(only_tasks(store.revision(), vec![at(20, Status::Lost)]), now());
    assert_eq!(store.task("t").unwrap().status, Status::Lost);
    assert!(store.task("gone").is_none());
}

#[test]
fn a_removed_task_does_not_come_back_with_a_late_update() {
    let mut store = store(vec![], vec![at(10, Status::Working)]);
    assert!(store.apply(removed("t"), now()).contains(Changes::TASKS));
    assert_eq!(store.apply(updated(at(11, Status::Stopped)), now()), Changes::empty());
    assert!(store.task("t").is_none());
}

#[test]
fn link_lost_forgets_running() {
    let mut store = store(vec![bot("b")], vec![at(10, Status::Working), at_id("other")]);
    store.apply(run("b", true), now());
    store.apply(tool(1, "one", ToolStatus::Running), now());
    assert_eq!(mark(&store, &bot_target("b")), Mark::Working);
    assert_eq!(mark(&store, &task_target("t")), Mark::Working);

    store.link_lost();
    assert_eq!(mark(&store, &bot_target("b")), Mark::None);
    assert_eq!(mark(&store, &task_target("t")), Mark::None);
    assert!(store.phase("t").is_none());
    assert_eq!(
        store.stale(),
        Changes::BOTS | Changes::TASKS | Changes::PROJECTS | Changes::NEEDS | Changes::SETTINGS
    );

    // Back again: an update speaks for its own task, the list for all of them.
    store.apply(updated(at(20, Status::Working)), now());
    assert_eq!(mark(&store, &task_target("t")), Mark::Working);
    assert_eq!(mark(&store, &task_target("other")), Mark::None);
    let mut running = bot("b");
    running.running = true;
    let snapshot = all(&store, vec![running], vec![at(20, Status::Working), at_id("other")], vec![]);
    store.load(snapshot, now());
    assert_eq!(mark(&store, &bot_target("b")), Mark::Working);
    assert_eq!(mark(&store, &task_target("other")), Mark::Working);
    assert_eq!(store.stale(), Changes::empty());
    // What ran before the link was lost may have ended since.
    assert!(matches!(store.phase("t"), Some(Phase::Working)));
}

fn at_id(id: &str) -> Session {
    task(id, Status::Working, time(DAY, 1))
}

fn event(id: i64, text: &str, body: EventBody) -> DaemonEvent {
    DaemonEvent::AgentEvent(Box::new(happened("t", id, text, body)))
}

fn call(id: &str, status: ToolStatus) -> ToolCall {
    ToolCall { id: id.into(), name: format!("tool {id}"), status, ..ToolCall::default() }
}

fn tool(event_id: i64, id: &str, status: ToolStatus) -> DaemonEvent {
    event(event_id, "", EventBody::Tool(call(id, status)))
}

fn result(event_id: i64, id: &str) -> DaemonEvent {
    event(event_id, "", EventBody::ToolResult(call(id, ToolStatus::Ok)))
}

fn of_kind(kind: &str) -> Store {
    store(vec![], vec![Session { kind: kind.into(), ..at(10, Status::Working) }])
}

#[test]
fn waiting_beats_a_running_tool() {
    let mut store = of_kind("claude");
    store.apply(tool(1, "one", ToolStatus::Running), now());
    let mut waiting = at(20, Status::NeedsYou);
    store.apply(updated(waiting.clone()), now());
    assert!(matches!(store.phase("t"), Some(Phase::Waiting)));
    waiting.questions = vec![QuestionRequest { id: "q".into(), ..QuestionRequest::default() }];
    store.apply(updated(waiting.clone()), now());
    assert!(matches!(store.phase("t"), Some(Phase::Question(q)) if q.id == "q"));
    waiting.pending = vec![permission("p")];
    store.apply(updated(waiting), now());
    assert!(matches!(store.phase("t"), Some(Phase::Approval(p)) if p.id == "p"));
}

#[test]
fn tools_run_side_by_side() {
    let mut store = of_kind("claude");
    store.apply(event(1, "go", EventBody::Prompt), now());
    store.apply(tool(2, "one", ToolStatus::Running), now());
    store.apply(tool(3, "two", ToolStatus::Running), now());
    // Arrives complete and never gets a result.
    store.apply(tool(4, "plan", ToolStatus::Ok), now());
    assert!(matches!(store.phase("t"), Some(Phase::Tool { call, open: 2 }) if call.id == "two"));
    assert_eq!(store.apply(result(5, "two"), now()), Changes::TASKS);
    assert!(matches!(store.phase("t"), Some(Phase::Tool { call, open: 1 }) if call.id == "one"));
    store.apply(result(6, "one"), now());
    assert!(matches!(store.phase("t"), Some(Phase::Working)));
}

#[test]
fn a_tool_without_a_result_ends_with_its_turn() {
    let mut store = of_kind("claude");
    store.apply(tool(1, "one", ToolStatus::Running), now());
    store.apply(event(2, "", EventBody::TurnDone(TurnDone::default())), now());
    assert!(matches!(store.phase("t"), Some(Phase::Working)));
}

#[test]
fn a_fetched_history_and_live_events_may_come_in_any_order() {
    let mut store = of_kind("claude");
    store.apply(result(5, "one"), now());
    store.apply(tool(6, "three", ToolStatus::Running), now());
    let history = [
        happened("t", 1, "", EventBody::Tool(call("last turn", ToolStatus::Running))),
        happened("t", 2, "go", EventBody::Prompt),
        happened("t", 3, "", EventBody::Tool(call("one", ToolStatus::Running))),
        happened("t", 4, "", EventBody::Tool(call("two", ToolStatus::Running))),
    ];
    store.load_events(&history, store.revision());
    assert!(matches!(store.phase("t"), Some(Phase::Tool { call, open: 2 }) if call.id == "three"));
    store.apply(result(7, "three"), now());
    assert!(matches!(store.phase("t"), Some(Phase::Tool { call, open: 1 }) if call.id == "two"));
}

#[test]
fn background_agents_work_on_after_the_turn() {
    let mut store = of_kind("claude");
    store.apply(event(1, "go", EventBody::Prompt), now());
    store.apply(updated(Session { subagents: 2, ..at(20, Status::Working) }), now());
    assert!(matches!(store.phase("t"), Some(Phase::Working)));
    store.apply(event(2, "", EventBody::TurnDone(TurnDone::default())), now());
    assert!(matches!(store.phase("t"), Some(Phase::Background(2))));
    store.apply(event(3, "", EventBody::Working), now());
    assert!(matches!(store.phase("t"), Some(Phase::Working)));
}

#[test]
fn thinking_and_writing_are_read_per_agent() {
    let activity = |store: &mut Store, id, text: &str| {
        store.apply(event(id, text, EventBody::Activity), now());
    };
    let mut codex = of_kind("codex");
    activity(&mut codex, 1, "Thinking: about the test");
    assert!(matches!(codex.phase("t"), Some(Phase::Thinking("about the test"))));
    activity(&mut codex, 2, "Writing: The test");
    assert!(matches!(codex.phase("t"), Some(Phase::Writing("The test"))));
    activity(&mut codex, 3, "Retrying after an error: 500");
    assert!(matches!(codex.phase("t"), Some(Phase::Working)));
    activity(&mut codex, 4, "Thinking: again");
    codex.apply(event(5, "a thought", EventBody::Reasoning(Id::default())), now());
    assert!(matches!(codex.phase("t"), Some(Phase::Working)));

    let mut omp = of_kind("omp");
    activity(&mut omp, 1, "Thinking");
    assert!(matches!(omp.phase("t"), Some(Phase::Thinking(""))));
    activity(&mut omp, 2, "Writing a response");
    assert!(matches!(omp.phase("t"), Some(Phase::Writing(""))));
    activity(&mut omp, 3, "Preparing a tool call");
    assert!(matches!(omp.phase("t"), Some(Phase::PreparingTool)));
    activity(&mut omp, 4, "Compacting context");
    assert!(matches!(omp.phase("t"), Some(Phase::Compacting)));

    // Claude never says it: a command that starts with the word is not a thought.
    let mut claude = of_kind("claude");
    activity(&mut claude, 1, "Thinking: not really");
    assert!(matches!(claude.phase("t"), Some(Phase::Working)));
}

#[test]
fn a_task_that_ended_has_no_tool() {
    for (status, expected) in [
        (Status::Done, Phase::Done),
        (Status::Failed, Phase::Failed),
        (Status::Stopped, Phase::Stopped),
        (Status::Lost, Phase::Lost),
        (Status::Idle, Phase::Idle),
        (Status::Other("later".into()), Phase::Idle),
    ] {
        let mut store = of_kind("claude");
        store.apply(tool(1, "one", ToolStatus::Running), now());
        store.apply(updated(at(20, status)), now());
        assert_eq!(store.phase("t"), Some(expected));
    }
}

#[test]
fn a_list_from_before_the_link_was_lost_is_dropped() {
    let mut store = store(vec![], vec![at(10, Status::Working)]);
    let since = store.revision();
    store.link_lost();
    assert_eq!(store.load(only_tasks(since, vec![at(10, Status::Working)]), now()), Changes::empty());
    assert!(store.stale().contains(Changes::TASKS));
    assert_eq!(mark(&store, &task_target("t")), Mark::None);
}

#[test]
fn a_dropped_update_makes_the_list_stale() {
    let mut store = store(vec![], vec![at(100, Status::Working)]);
    store.apply(updated(at(101, Status::Working)), now());
    assert_eq!(store.stale(), Changes::empty());
    // Late, or the clock of the computer was set back: only the daemon can tell.
    store.apply(updated(at(95, Status::Done)), now());
    assert_eq!(store.stale(), Changes::TASKS);
    store.load(only_tasks(store.revision(), vec![at(95, Status::Done)]), now());
    assert_eq!(store.task("t").unwrap().status, Status::Done);
    assert_eq!(store.stale(), Changes::empty());
    store.apply(updated(at(96, Status::Working)), now());
    assert_eq!(store.task("t").unwrap().status, Status::Working);
}

#[test]
fn a_history_from_before_the_link_was_lost_is_dropped() {
    let mut store = of_kind("claude");
    let history = [happened("t", 1, "", EventBody::Tool(call("one", ToolStatus::Running)))];
    let since = store.revision();
    store.link_lost();
    assert_eq!(store.load_events(&history, since), Changes::empty());
    store.load(only_tasks(store.revision(), vec![at(10, Status::Working)]), now());
    assert!(matches!(store.phase("t"), Some(Phase::Working)));
    store.load_events(&history, store.revision());
    assert!(matches!(store.phase("t"), Some(Phase::Tool { .. })));
}
