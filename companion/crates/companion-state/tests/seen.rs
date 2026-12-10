//! What is new since the owner looked.

mod common;

use common::*;
use companion_protocol::{
    DaemonEvent,
    agents::{Session, Status},
    chat::{Bot, Message, MessageStatus, Role},
    settings::Setting,
};
use companion_state::{Mark, Seen, Snapshot, Store};
use serde_json::{Value, json};

fn restarted(store: &mut Store, bots: Vec<Bot>, tasks: Vec<Session>) -> Store {
    let saved = store.save_seen().expect("something to save");
    assert_eq!(saved.key, "companion.seen");
    let mut next = Store::default();
    let mut snapshot = all(&next, bots, tasks, vec![project("web")]);
    snapshot.settings = Some([(saved.key, saved.value)].into());
    next.load(snapshot, now());
    next
}

#[test]
fn at_the_first_start_nothing_is_new() {
    let mut live = task("live", Status::Done, time(19, 0));
    (live.live, live.turns) = (true, 1);
    let old = task("old", Status::Done, time(2, 0));
    let mut store = Store::default();
    let snapshot = all(&store, vec![answered("b", ms(19, 0))], vec![live.clone(), old], vec![]);
    store.load(snapshot, now());
    assert_eq!(mark(&store, &bot_target("b")), Mark::None);
    assert_eq!(mark(&store, &task_target("live")), Mark::None);
    assert_eq!(task_ids(&sidebar(&store)), ["live"]);

    // The daemon stops and ends the idle process of the finished task: no news either.
    (live.live, live.updated_at) = (false, time(21, 0));
    let next = restarted(&mut store, vec![answered("b", ms(19, 0))], vec![live]);
    assert_eq!(mark(&next, &task_target("live")), Mark::None);
    assert_eq!(mark(&next, &bot_target("b")), Mark::None);
}

#[test]
fn an_answer_is_new_until_looked_at() {
    let b = bot_target("b");
    let mut store = store(vec![bot("b")], vec![]);
    store.apply(said(message("b", 1, Role::User, "hi")), now());
    assert_eq!(mark(&store, &b), Mark::None);
    store.apply(said(message("b", 2, Role::Assistant, "hello")), now());
    assert_eq!(mark(&store, &b), Mark::New);
    assert!(store.look(&b, now() + 10_000).contains(companion_state::Changes::BOTS));
    assert_eq!(mark(&store, &b), Mark::None);
    // Sent again without a change, as after a card in it was updated.
    store.apply(said(message("b", 2, Role::Assistant, "hello")), now());
    assert_eq!(mark(&store, &b), Mark::None);
    store.apply(said(message("b", 20, Role::Assistant, "and this")), now());
    assert_eq!(mark(&store, &b), Mark::New);
}

#[test]
fn an_answer_that_ends_after_the_look_is_new() {
    let b = bot_target("b");
    let mut store = store(vec![bot("b")], vec![]);
    store.apply(run("b", true), now());
    let answer = message("b", 2, Role::Assistant, "hel");
    store.apply(said(Message { status: MessageStatus::Running, finished_at: 0, ..answer.clone() }), now());
    store.look(&b, now() + 5_000);

    // The app is closed, and the answer is finished when it starts again.
    let mut closed = restarted(&mut store, vec![answered("b", answer.created_at)], vec![]);
    assert_eq!(mark(&closed, &b), Mark::New);
    closed.look(&b, now() + 90_000);
    assert_eq!(mark(&closed, &b), Mark::None);

    // Or the app stays open.
    store.apply(said(Message { finished_at: now() + 60_000, ..answer }), now());
    store.apply(run("b", false), now());
    assert_eq!(mark(&store, &b), Mark::New);
}

#[test]
fn an_answer_the_owner_stopped_is_not_new() {
    let mut store = store(vec![bot("b")], vec![]);
    let stopped = message("b", 2, Role::Assistant, "hel");
    store.apply(said(Message { status: MessageStatus::Canceled, ..stopped }), now());
    assert_eq!(mark(&store, &bot_target("b")), Mark::None);
}

#[test]
fn a_finished_turn_is_new_until_looked_at() {
    let t = task_target("t");
    let turn = |turns, status, second| Session { turns, ..task("t", status, time(DAY, second)) };
    let mut store = store(vec![], vec![turn(0, Status::Working, 1)]);
    store.look(&t, now());
    store.apply(updated(turn(1, Status::Done, 2)), now());
    assert_eq!(mark(&store, &t), Mark::New);
    store.look(&t, now());
    assert_eq!(mark(&store, &t), Mark::None);

    // A rename, a pin or new counts of changed lines are not news, also after a restart.
    let renamed = Session { title: "Renamed".into(), ..turn(1, Status::Done, 300) };
    store.apply(updated(renamed.clone()), now());
    assert_eq!(mark(&store, &t), Mark::None);
    assert_eq!(mark(&restarted(&mut store, vec![], vec![renamed]), &t), Mark::None);

    store.apply(updated(turn(2, Status::Done, 400)), now());
    assert_eq!(mark(&store, &t), Mark::New);
}

#[test]
fn a_task_cut_off_by_a_restart_is_new_but_one_the_owner_stopped_is_not() {
    let t = task_target("t");
    let mut store = store(vec![], vec![task("t", Status::Working, time(DAY, 1))]);
    store.look(&t, now());
    let stopped = task("t", Status::Stopped, time(DAY, 2));
    let cut = |status, error: &str| Session { error: error.into(), ..task("t", status, time(DAY, 2)) };
    for (next, expected) in [
        (cut(Status::Lost, "The daemon restarted"), Mark::New),
        (cut(Status::Stopped, "The daemon shut down"), Mark::New),
        (stopped, Mark::None),
    ] {
        let tasks = Some(vec![next]);
        store.load(Snapshot { since: store.revision(), tasks, ..Snapshot::default() }, now());
        assert_eq!(mark(&store, &t), expected);
    }
}

#[test]
fn looking_again_saves_nothing() {
    let b = bot_target("b");
    let mut store = store(vec![answered("b", ms(9, 0))], vec![task("t", Status::Working, time(19, 0))]);
    store.save_seen();
    store.look(&b, now());
    store.look(&task_target("t"), now());
    let saved = store.save_seen().unwrap();
    for later in 1..5 {
        assert!(store.look(&b, now() + later).is_empty());
        assert!(store.look(&task_target("t"), now() + later).is_empty());
    }
    assert!(store.save_seen().is_none());
    // Our own save comes back as an event.
    store.apply(DaemonEvent::SettingsChanged(saved), now());
    assert!(store.save_seen().is_none());
}

#[test]
fn an_older_saved_value_does_not_undo_a_look() {
    let b = bot_target("b");
    let mut store = store(vec![answered("b", ms(9, 0))], vec![]);
    let before = store.save_seen().unwrap();
    store.look(&b, now());
    store.apply(DaemonEvent::SettingsChanged(before), now());
    assert_eq!(mark(&store, &b), Mark::None);
    assert!(store.save_seen().is_some());
}

#[test]
fn at_most_500_looks_are_kept_and_forgotten_ones_are_not_new() {
    let mut store = store((0..600).map(|n| answered(&format!("b{n}"), ms(9, 0) + n)).collect(), vec![]);
    for n in 0..600 {
        store.look(&bot_target(&format!("b{n}")), ms(10, 0) + n);
    }
    let saved = store.save_seen().unwrap();
    assert_eq!(saved.value["bots"].as_object().unwrap().len(), 500);
    assert!(saved.value.to_string().len() < 256 << 10);
    assert!(sidebar(&store).bots.iter().all(|row| row.mark == Mark::None));
    store.apply(said(message("b0", 1, Role::Assistant, "news")), now());
    assert_eq!(mark(&store, &bot_target("b0")), Mark::New);
}

#[test]
fn a_damaged_value_counts_as_a_first_start() {
    for value in [Value::Null, json!("x"), json!({"since": "yesterday"}), json!([1]), json!({"bots": 3})] {
        assert!(serde_json::from_value::<Seen>(value.clone()).is_err(), "{value}");
        let mut store = Store::default();
        let mut snapshot = all(&store, vec![answered("b", ms(9, 0))], vec![], vec![]);
        snapshot.settings = Some([("companion.seen".to_string(), value)].into());
        store.load(snapshot, now());
        assert_eq!(mark(&store, &bot_target("b")), Mark::None);
        assert!(store.save_seen().is_some());
    }
}

#[test]
fn event_during_fetch_wins_over_fetched_settings() {
    let mut store = store(vec![], vec![]);
    let since = store.revision();
    let set = |key: &str, value: i64| Setting { key: key.into(), value: json!(value) };
    store.apply(DaemonEvent::SettingsChanged(set("a", 2)), now());
    let fetched = [("a".to_string(), json!(1)), ("b".to_string(), json!(1))].into();
    store.load(Snapshot { since, settings: Some(fetched), ..Snapshot::default() }, now());
    assert_eq!(store.setting("a"), Some(&json!(2)));
    assert_eq!(store.setting("b"), Some(&json!(1)));
    assert_eq!(store.setting("c"), None);
}

#[test]
fn a_failure_is_marked_until_looked_at() {
    let mut store = store(vec![bot("b")], vec![task("t", Status::Failed, time(19, 0))]);
    store
        .apply(said(Message { status: MessageStatus::Error, ..message("b", 2, Role::Assistant, "") }), now());
    for target in [bot_target("b"), task_target("t")] {
        assert_eq!(mark(&store, &target), Mark::Failed);
        store.look(&target, now());
        assert_eq!(mark(&store, &target), Mark::None);
    }
}

#[test]
fn a_stopped_answer_is_not_new_after_a_restart_either() {
    let mut store = store(vec![bot("b")], vec![]);
    let stopped = Message { status: MessageStatus::Canceled, ..message("b", 2, Role::Assistant, "hel") };
    let at = stopped.created_at;
    store.apply(said(stopped), now());
    let next = restarted(&mut store, vec![answered("b", at)], vec![]);
    assert_eq!(mark(&next, &bot_target("b")), Mark::None);
}

#[test]
fn a_task_that_worked_at_the_first_start_is_new_when_it_ends() {
    let mut store = Store::default();
    let snapshot = all(&store, vec![], vec![task("t", Status::Working, time(19, 0))], vec![]);
    store.load(snapshot, now());
    let done = Session { turns: 1, ..task("t", Status::Done, time(19, 0)) };
    // Also when the app was closed at that moment.
    let next = restarted(&mut store, vec![], vec![done]);
    assert_eq!(mark(&next, &task_target("t")), Mark::New);
}

#[test]
fn looks_survive_when_the_daemon_lost_them() {
    let mut store = store(vec![answered("b", ms(9, 0))], vec![]);
    store.look(&bot_target("b"), now());
    store.save_seen();
    let settings = Some(Default::default());
    store.load(Snapshot { since: store.revision(), settings, ..Snapshot::default() }, now());
    assert_eq!(mark(&store, &bot_target("b")), Mark::None);
    assert!(store.save_seen().is_some());
}

/// The daemon makes an answer again in place: the same message, with the same time.
fn again(store: &mut Store, answer: &Message, status: MessageStatus) {
    store.apply(run("b", true), now());
    let empty = Message { status: MessageStatus::Running, parts: vec![], finished_at: 0, ..answer.clone() };
    store.apply(said(empty), now());
    store.apply(said(Message { status, ..answer.clone() }), now());
    store.apply(run("b", false), now());
}

#[test]
fn a_regenerated_answer_is_new_again() {
    let b = bot_target("b");
    let mut store = store(vec![bot("b")], vec![]);
    let answer = message("b", 2, Role::Assistant, "hello");
    store.apply(said(answer.clone()), now());
    for _ in 0..2 {
        store.look(&b, now());
        assert_eq!(mark(&store, &b), Mark::None);
        again(&mut store, &answer, MessageStatus::Complete);
        assert_eq!(mark(&store, &b), Mark::New);
    }
    store.look(&b, now());
    let next = restarted(&mut store, vec![answered("b", answer.created_at)], vec![]);
    assert_eq!(mark(&next, &b), Mark::None);
}

#[test]
fn a_retry_that_fails_again_is_marked_again() {
    let b = bot_target("b");
    let mut store = store(vec![bot("b")], vec![]);
    let answer = Message { status: MessageStatus::Error, ..message("b", 2, Role::Assistant, "") };
    store.apply(said(answer.clone()), now());
    // The old failure says nothing about the answer that is being made.
    store.apply(said(Message { status: MessageStatus::Running, ..answer.clone() }), now());
    assert_eq!(mark(&store, &b), Mark::Working);
    store.apply(said(answer.clone()), now());
    store.apply(run("b", false), now());
    store.look(&b, now());
    assert_eq!(mark(&store, &b), Mark::None);
    again(&mut store, &answer, MessageStatus::Error);
    assert_eq!(mark(&store, &b), Mark::Failed);
}

#[test]
fn an_answer_regenerated_after_a_stop_is_new() {
    let b = bot_target("b");
    let mut store = store(vec![bot("b")], vec![]);
    let answer = message("b", 2, Role::Assistant, "hello");
    store.apply(said(Message { status: MessageStatus::Canceled, ..answer.clone() }), now());
    again(&mut store, &answer, MessageStatus::Complete);
    assert_eq!(mark(&store, &b), Mark::New);
    again(&mut store, &answer, MessageStatus::Canceled);
    assert_eq!(mark(&store, &b), Mark::None);
}

#[test]
fn a_look_while_an_answer_is_made_again_does_not_count_for_its_end() {
    let b = bot_target("b");
    let mut store = store(vec![bot("b")], vec![]);
    let answer = message("b", 2, Role::Assistant, "hello");
    store.apply(said(answer.clone()), now());
    store.look(&b, now());
    let old = store.save_seen().unwrap();
    store.apply(said(Message { status: MessageStatus::Running, ..answer.clone() }), now());
    store.look(&b, now());
    // The save of the first look comes back only now.
    store.apply(DaemonEvent::SettingsChanged(old), now());

    // The app is closed, and the answer is finished when it starts again.
    let closed = restarted(&mut store, vec![answered("b", answer.created_at)], vec![]);
    assert_eq!(mark(&closed, &b), Mark::New);
    // Or the app stays open.
    store.apply(said(answer), now());
    store.apply(run("b", false), now());
    assert_eq!(mark(&store, &b), Mark::New);
}

#[test]
fn an_answer_from_before_the_first_start_is_new_when_regenerated() {
    let b = bot_target("b");
    let mut store = Store::default();
    let answer = Message { created_at: ms(19, 0), ..message("b", 2, Role::Assistant, "hello") };
    let snapshot = all(&store, vec![answered("b", answer.created_at)], vec![], vec![]);
    store.load(snapshot, now());
    assert_eq!(mark(&store, &b), Mark::None);
    again(&mut store, &answer, MessageStatus::Complete);
    assert_eq!(mark(&store, &b), Mark::New);
    store.look(&b, now());
    assert_eq!(mark(&store, &b), Mark::None);
}

#[test]
fn an_answer_is_new_when_the_clock_was_set_back() {
    let b = bot_target("b");
    let mut store = store(vec![bot("b")], vec![]);
    store.apply(said(message("b", 2, Role::Assistant, "hello")), now());
    store.look(&b, now());
    let back = |seq, role| Message { created_at: now() - 5_000 + seq, ..message("b", seq, role, "later") };
    store.apply(said(back(3, Role::User)), now());
    again(&mut store, &back(4, Role::Assistant), MessageStatus::Complete);
    assert_eq!(mark(&store, &b), Mark::New);
}

#[test]
fn a_look_at_a_later_message_stays_while_an_answer_is_written() {
    let b = bot_target("b");
    let mut store = store(vec![bot("b")], vec![]);
    let writing = said(Message { status: MessageStatus::Running, ..message("b", 2, Role::Assistant, "hel") });
    store.apply(writing.clone(), now());
    // The card of a phone call is posted meanwhile, and is complete at once.
    store.apply(said(message("b", 3, Role::Assistant, "call")), now());
    store.look(&b, now());
    assert!(store.save_seen().is_some());
    store.apply(writing, now());
    assert!(store.look(&b, now()).is_empty());
    assert!(store.save_seen().is_none());
}

#[test]
fn a_fetched_list_keeps_the_order_of_messages() {
    let mut store = store(vec![bot("b")], vec![]);
    let asked = Message { created_at: now(), ..message("b", 7, Role::User, "hi") };
    store.apply(said(asked), now());
    let last = store.bot("b").unwrap().last_message.clone();
    let bots = Some(vec![Bot { last_message: last, ..bot("b") }]);
    store.load(Snapshot { since: store.revision(), bots, ..Snapshot::default() }, now());
    // The clock was set back before the answer.
    store.apply(
        said(Message { created_at: now() - 5_000, ..message("b", 8, Role::Assistant, "hello") }),
        now(),
    );
    assert_eq!(store.bot("b").unwrap().last_message.as_ref().unwrap().text, "hello");
}

#[test]
fn answers_are_new_when_the_chat_was_cleared_while_the_link_was_down() {
    let b = bot_target("b");
    // The daemon numbers the messages from the start again.
    let at = now() + 90_000;
    let answer = |status| Message { status, created_at: at, ..message("b", 2, Role::Assistant, "later") };
    let making = Bot { running: true, ..answered("b", at) };
    for old in [MessageStatus::Complete, MessageStatus::Error] {
        // The list comes while the answer is made.
        let mut made = store(vec![bot("b")], vec![]);
        made.apply(said(Message { status: old.clone(), ..message("b", 40, Role::Assistant, "old") }), now());
        if old == MessageStatus::Complete {
            made.look(&b, now());
        }
        made.link_lost();
        let snapshot = all(&made, vec![making.clone()], vec![], vec![]);
        made.load(snapshot, now());
        made.apply(said(answer(MessageStatus::Complete)), now());
        made.apply(run("b", false), now());
        assert_eq!(mark(&made, &b), Mark::New);

        // Or the answer ends before the list is there.
        let mut ended = store(vec![bot("b")], vec![]);
        ended.apply(said(Message { status: old, ..message("b", 40, Role::Assistant, "old") }), now());
        ended.look(&b, now());
        ended.link_lost();
        let snapshot = all(&ended, vec![making.clone()], vec![], vec![]);
        ended.apply(said(answer(MessageStatus::Running)), now());
        ended.apply(said(answer(MessageStatus::Complete)), now());
        ended.load(snapshot, now());
        ended.apply(run("b", false), now());
        assert_eq!(mark(&ended, &b), Mark::New);
    }
}

#[test]
fn an_undone_look_is_kept_when_there_are_too_many() {
    let name = |n: i64| if n == 0 { "b".to_string() } else { format!("b{n}") };
    let mut store = store((0..=501).map(|n| answered(&name(n), ms(9, 0) + n)).collect(), vec![]);
    // One more than are kept: the look at the oldest is forgotten.
    for n in 0..=500 {
        store.look(&bot_target(&name(n)), now());
    }
    let full = store.save_seen().unwrap();
    assert!(full.value["bots"].get("b").is_none());

    let answer = Message { created_at: ms(9, 0), ..message("b", 2, Role::Assistant, "hello") };
    let running = Message { status: MessageStatus::Running, ..answer.clone() };
    store.apply(said(running.clone()), now());
    let undone = store.save_seen().expect("the look was undone");
    store.apply(said(running), now());
    assert!(store.save_seen().is_none(), "it is undone once");
    store.apply(said(answer), now());
    store.apply(run("b", false), now());
    assert_eq!(mark(&store, &bot_target("b")), Mark::New);

    // Later looks do not push it out either, and saves that come back late settle.
    store.look(&bot_target("b501"), now());
    let last = store.save_seen().unwrap();
    assert_eq!(last.value["bots"].as_object().unwrap().len(), 500);
    for saved in [full, undone, last] {
        store.apply(DaemonEvent::SettingsChanged(saved), now());
    }
    assert!(store.save_seen().is_none());
    assert_eq!(mark(&store, &bot_target("b")), Mark::New);
    store.look(&bot_target("b"), now());
    assert!(sidebar(&store).bots.iter().all(|row| row.mark == Mark::None));
}
