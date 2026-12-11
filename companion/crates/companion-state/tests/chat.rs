//! Conversations from pages, messages and added text.

mod common;

use common::*;
use companion_protocol::{
    DaemonEvent,
    chat::{Bot, BotAction, Message, MessageDelta, MessagePage, MessageStatus, PartKind, Role},
};
use companion_state::{Changes, MAX_MESSAGES, Snapshot, Store};

fn m(seq: i64, text: &str) -> Message {
    message("a", seq, if seq % 2 == 1 { Role::User } else { Role::Assistant }, text)
}

fn range(from: i64, to: i64) -> Vec<Message> {
    (from..=to).map(|seq| m(seq, "fetched")).collect()
}

fn page(from: i64, to: i64, has_more: bool) -> MessagePage {
    MessagePage { messages: range(from, to), has_more }
}

fn running(seq: i64, text: &str) -> Message {
    Message { status: MessageStatus::Running, ..m(seq, text) }
}

fn delta(message: &str, from: usize, text: &str) -> MessageDelta {
    MessageDelta {
        bot_id: "a".into(),
        message_id: message.into(),
        part: 0,
        kind: PartKind::Text,
        from,
        text: text.into(),
    }
}

/// A store with the conversation of bot `a` open and loaded.
fn opened(first: MessagePage) -> Store {
    let mut store = store(vec![bot("a"), bot("b")], vec![]);
    let since = store.open_chat("a");
    store.load_messages("a", first, since);
    store
}

fn seqs(store: &Store) -> Vec<i64> {
    store.chat("a").unwrap().messages().iter().map(|m| m.seq).collect()
}

fn text(store: &Store, at: usize) -> &str {
    &store.chat("a").unwrap().messages()[at].parts[0].text
}

#[test]
fn messages_are_kept_by_bot_and_only_for_opened_chats() {
    let mut store = opened(page(1, 2, false));
    let changes = store.apply(said(message("b", 9, Role::Assistant, "elsewhere")), now());
    assert!(changes.contains(Changes::BOTS) && !changes.contains(Changes::CHAT));
    assert!(store.chat("b").is_none());
    assert!(store.apply(said(m(3, "here")), now()).contains(Changes::CHAT));
    assert_eq!(seqs(&store), [1, 2, 3]);
}

#[test]
fn a_message_replaces_itself_and_stays_in_order() {
    let mut store = opened(page(1, 2, false));
    store.apply(said(m(5, "later")), now());
    store.apply(said(running(4, "Hel")), now());
    store.apply(said(m(4, "Hello")), now());
    assert_eq!(seqs(&store), [1, 2, 4, 5]);
    assert_eq!(text(&store, 2), "Hello");
}

#[test]
fn added_text_counts_in_utf16_units() {
    let mut store = opened(page(1, 1, false));
    store.apply(said(running(2, "a😀é")), now()); // 4 units, 7 bytes, 3 characters
    for wrong in [0, 3, 5, 7] {
        assert_eq!(
            store.apply(DaemonEvent::ChatDelta(delta("m2", wrong, "x")), now()),
            Changes::empty(),
            "{wrong}"
        );
    }
    assert_eq!(store.apply(DaemonEvent::ChatDelta(delta("m2", 4, "👍")), now()), Changes::CHAT);
    assert_eq!(store.apply(DaemonEvent::ChatDelta(delta("m2", 6, "!")), now()), Changes::CHAT);
    assert_eq!(text(&store, 1), "a😀é👍!");
}

#[test]
fn text_that_does_not_line_up_waits_for_the_next_snapshot() {
    let mut store = opened(page(1, 1, false));
    store.apply(said(running(2, "Hel")), now());
    let other_part = MessageDelta { part: 4, ..delta("m2", 3, "no such part") };
    let other_kind = MessageDelta { kind: PartKind::Reasoning, ..delta("m2", 3, "wrong kind") };
    let other_bot = MessageDelta { bot_id: "b".into(), ..delta("m2", 3, "not open") };
    for wrong in [delta("m2", 10, "missed"), delta("ghost", 0, "?"), other_part, other_kind, other_bot] {
        assert_eq!(store.apply(DaemonEvent::ChatDelta(wrong), now()), Changes::empty());
    }
    assert_eq!(text(&store, 1), "Hel");
    store.apply(said(running(2, "Hello wor")), now());
    store.apply(DaemonEvent::ChatDelta(delta("m2", 9, "ld")), now());
    assert_eq!(text(&store, 1), "Hello world");
}

#[test]
fn event_during_fetch_wins_over_fetched_page() {
    let mut store = opened(page(1, 2, false));
    store.apply(said(running(4, "before")), now());
    let since = store.open_chat("a");
    store.apply(DaemonEvent::ChatDelta(delta("m4", 6, ", live")), now());
    store.apply(said(m(5, "new")), now());
    // The database is behind the events while an answer is written.
    store.load_messages("a", page(1, 4, false), since);
    assert_eq!(seqs(&store), [1, 2, 3, 4, 5]);
    assert_eq!(text(&store, 1), "fetched");
    assert_eq!(text(&store, 3), "before, live");
    assert_eq!(text(&store, 4), "new");
}

#[test]
fn an_event_before_the_first_page_is_kept() {
    let mut store = store(vec![bot("a")], vec![]);
    let since = store.open_chat("a");
    assert!(!store.chat("a").unwrap().loaded());
    store.apply(said(m(3, "live")), now());
    store.load_messages("a", page(1, 2, false), since);
    assert!(store.chat("a").unwrap().loaded());
    assert_eq!(seqs(&store), [1, 2, 3]);
}

#[test]
fn an_older_answer_never_replaces_a_newer_one() {
    let mut store = opened(page(1, 2, false));
    let first = store.open_chat("a");
    store.apply(said(m(3, "live")), now());
    let second = store.open_chat("a");
    store.load_messages("a", page(1, 3, false), second);
    assert_eq!(store.load_messages("a", page(1, 2, false), first), Changes::empty());
    assert_eq!(seqs(&store), [1, 2, 3]);
}

#[test]
fn a_message_that_is_gone_from_the_page_is_dropped() {
    let mut store = opened(page(1, 4, false));
    let since = store.open_chat("a");
    store.load_messages("a", MessagePage { messages: vec![m(1, "x"), m(4, "y")], has_more: false }, since);
    assert_eq!(seqs(&store), [1, 4]);
}

#[test]
fn cleared_empties_the_chat_and_numbers_may_start_again() {
    let mut store = opened(page(10, 20, true));
    let before = store.open_chat("a");
    assert!(store.apply(changed("a", BotAction::Cleared), now()).contains(Changes::CHAT | Changes::BOTS));
    let chat = store.chat("a").unwrap();
    assert!(chat.messages().is_empty() && chat.loaded() && !chat.has_more() && !chat.stale());
    assert!(store.bot("a").unwrap().last_message.is_none());

    // Answers to what was asked before are about messages that no longer exist.
    store.load_messages("a", page(10, 20, true), before);
    store.load_older("a", page(1, 9, false), 10, before);
    assert!(seqs(&store).is_empty());

    store.apply(said(m(2, "fresh")), now());
    assert_eq!(seqs(&store), [2]);
}

#[test]
fn earlier_messages_go_in_front_once() {
    let mut store = opened(page(51, 60, true));
    let since = store.revision();
    store.apply(said(m(61, "live")), now());
    assert_eq!(store.load_older("a", page(41, 50, true), 51, since), Changes::CHAT);
    assert!(store.chat("a").unwrap().has_more());
    assert_eq!(store.load_older("a", page(41, 50, true), 51, since), Changes::empty());
    store.load_older("a", page(31, 40, false), 41, since);
    assert!(!store.chat("a").unwrap().has_more());
    assert_eq!(seqs(&store), (31..=61).collect::<Vec<_>>());

    // Fetching the end again keeps what was read back.
    let since = store.open_chat("a");
    store.load_messages("a", page(55, 64, true), since);
    assert_eq!(seqs(&store), (31..=64).collect::<Vec<_>>());
    assert!(!store.chat("a").unwrap().has_more());
}

#[test]
fn messages_missed_while_the_link_was_lost_leave_no_gap() {
    let mut store = opened(page(1, 10, false));
    store.link_lost();
    assert!(store.chat("a").unwrap().stale());
    let since = store.open_chat("a");
    store.load_messages("a", page(71, 120, true), since);
    assert!(!store.chat("a").unwrap().stale());
    assert_eq!(seqs(&store), (71..=120).collect::<Vec<_>>());
    assert!(store.chat("a").unwrap().has_more());
}

#[test]
fn a_long_chat_is_trimmed_unless_someone_reads_back() {
    let limit = MAX_MESSAGES as i64;
    let mut store = opened(page(1, limit, false));
    store.apply(said(m(limit + 1, "more")), now());
    assert_eq!(seqs(&store), (2..=limit + 1).collect::<Vec<_>>());
    assert!(store.chat("a").unwrap().has_more());

    store.load_older("a", page(1, 1, false), 2, store.revision());
    store.apply(said(m(limit + 2, "more")), now());
    assert_eq!(seqs(&store).len(), MAX_MESSAGES + 2);
}

#[test]
fn the_queue_is_what_the_owner_sent_and_has_not_started() {
    let waiting = |seq, author: &str| Message {
        author: author.into(),
        status: MessageStatus::Pending,
        ..message("a", seq, Role::User, "later")
    };
    let mut store = opened(page(1, 1, false));
    store.apply(said(running(2, "working")), now());
    store.apply(said(waiting(3, "user")), now());
    store.apply(said(waiting(4, "automation:1")), now());
    store.apply(said(waiting(5, "user")), now());
    let queue = |store: &Store| store.chat("a").unwrap().queue().map(|m| m.seq).collect::<Vec<_>>();
    assert_eq!(queue(&store), [3, 5]);
    store.apply(said(Message { status: MessageStatus::Complete, ..waiting(3, "user") }), now());
    store.apply(said(Message { status: MessageStatus::Canceled, ..waiting(5, "user") }), now());
    assert!(queue(&store).is_empty());
}

#[test]
fn archived_bots_take_their_chat_with_them() {
    let mut store = opened(page(1, 2, false));
    let since = store.revision();
    assert!(store.apply(changed("a", BotAction::Archived), now()).contains(Changes::CHAT | Changes::BOTS));
    assert!(store.chat("a").is_none() && store.bot("a").is_none());
    assert_eq!(store.load_messages("a", page(1, 2, false), since), Changes::empty());

    // A list from before the archiving does not bring it back; restoring does.
    let list = |since| Snapshot { since, bots: Some(vec![bot("a"), bot("b")]), ..Snapshot::default() };
    store.load(list(since), now());
    assert!(store.bot("a").is_none());
    store.apply(changed("a", BotAction::Restored), now());
    assert_eq!(store.stale(), Changes::BOTS);
    store.load(list(store.revision()), now());
    assert!(store.bot("a").is_some());
    assert_eq!(store.stale(), Changes::empty());
}

#[test]
fn event_during_fetch_wins_over_fetched_bots() {
    let mut store = Store::default();
    let since = store.revision();
    store.apply(run("a", true), now());
    store.apply(said(message("b", 5, Role::Assistant, "live")), now());
    let fetched = vec![bot("a"), Bot { running: true, ..answered("b", now()) }];
    store.load(Snapshot { since, bots: Some(fetched), ..Snapshot::default() }, now());
    assert!(store.bot("a").unwrap().running);
    let b = store.bot("b").unwrap();
    assert_eq!(b.last_message.as_ref().unwrap().text, "live");
    assert!(b.running);
}

#[test]
fn a_saved_bot_shows_at_once_and_an_older_list_does_not_undo_it() {
    let mut store = store(vec![bot("a")], vec![]);
    let before = store.revision();
    store.apply(changed("a", BotAction::Saved), now());
    assert_eq!(store.stale(), Changes::BOTS);
    let since = store.revision();
    let saved = |id: &str| Bot { name: "Saved".into(), ..bot(id) };
    assert!(store.put_bot(saved("a"), since).contains(Changes::BOTS));
    store.put_bot(saved("new"), since);
    store.load(Snapshot { since: before, bots: Some(vec![bot("a")]), ..Snapshot::default() }, now());
    assert_eq!(store.bot("a").unwrap().name, "Saved");
    assert_eq!(store.bot("new").unwrap().name, "Saved");
    assert_eq!(store.stale(), Changes::BOTS);
}

#[test]
fn text_being_written_does_not_redraw_the_sidebar() {
    let mut store = opened(page(1, 1, false));
    store.apply(run("a", true), now());
    assert_eq!(store.apply(said(running(2, "Hel")), now()), Changes::CHAT | Changes::BOTS);
    assert_eq!(store.apply(said(running(2, "Hello")), now()), Changes::CHAT);
}

#[test]
fn a_live_message_does_not_hide_the_gap_before_it() {
    let mut store = opened(page(1, 10, false));
    store.link_lost();
    store.apply(said(m(120, "live")), now());
    let since = store.open_chat("a");
    store.load_messages("a", page(71, 120, true), since);
    assert_eq!(seqs(&store), (71..=120).collect::<Vec<_>>());
}

#[test]
fn a_page_from_before_the_link_was_lost_is_dropped() {
    let mut store = opened(page(1, 10, true));
    let since = store.open_chat("a");
    store.link_lost();
    assert_eq!(store.load_messages("a", page(1, 11, false), since), Changes::empty());
    assert_eq!(store.load_older("a", page(0, 0, false), 1, since), Changes::empty());
    assert!(store.chat("a").unwrap().stale());
}

#[test]
fn a_change_of_a_message_that_was_not_fetched_is_ignored() {
    let mut store = opened(page(51, 60, true));
    assert!(!store.apply(said(m(5, "its card changed")), now()).contains(Changes::CHAT));
    assert_eq!(seqs(&store), (51..=60).collect::<Vec<_>>());
}

#[test]
fn closing_a_chat_forgets_what_was_read_back() {
    let last = MAX_MESSAGES as i64 + 50;
    let mut store = opened(page(51, last, true));
    store.load_older("a", page(1, 50, false), 51, store.revision());
    assert_eq!(seqs(&store).len(), MAX_MESSAGES + 50);
    store.close_chat("a");
    assert_eq!(seqs(&store), (51..=last).collect::<Vec<_>>());
    assert!(store.chat("a").unwrap().has_more());
}

#[test]
fn hidden_messages_and_calls_are_not_the_owners_queue() {
    let mut store = opened(page(1, 1, false));
    let mut hidden = Message { status: MessageStatus::Pending, ..message("a", 3, Role::User, "set up") };
    hidden.parts[0].hidden = true;
    store.apply(said(hidden), now());
    assert_eq!(store.chat("a").unwrap().queue().count(), 0);
    let call = Message { call_id: "c".into(), ..m(5, "on the phone") };
    assert_eq!(store.apply(said(call), now()), Changes::empty());
    assert_eq!(seqs(&store), [1, 3]);
}

#[test]
fn earlier_messages_stay_when_nothing_was_missed() {
    let mut store = opened(page(1, 10, false));
    store.apply(said(m(11, "live")), now());
    store.link_lost();
    let since = store.open_chat("a");
    store.load_messages("a", page(11, 12, true), since);
    assert_eq!(seqs(&store), (1..=12).collect::<Vec<_>>());
}

#[test]
fn a_change_of_an_old_message_does_not_hide_the_last_one() {
    let mut store = Store::default();
    store.apply(said(message("a", 1, Role::Assistant, "its card changed")), now());
    let fetched = vec![answered("a", now() + 60_000)];
    store.load(Snapshot { since: 0, bots: Some(fetched), ..Snapshot::default() }, now());
    assert_eq!(store.bot("a").unwrap().last_message.as_ref().unwrap().at, now() + 60_000);
}

#[test]
fn a_second_lost_link_does_not_hide_the_gap_of_the_first() {
    let mut store = opened(page(1, 10, false));
    store.link_lost();
    store.apply(said(m(21, "live")), now());
    store.apply(said(m(22, "live")), now());
    store.link_lost();
    let since = store.open_chat("a");
    store.load_messages("a", page(22, 71, true), since);
    assert_eq!(seqs(&store), (22..=71).collect::<Vec<_>>());
    assert!(store.chat("a").unwrap().has_more());
    assert_eq!(text(&store, 0), "fetched");
}
