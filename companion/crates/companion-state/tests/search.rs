//! Search in what the app already has (Ctrl+K).

mod common;

use common::*;
use companion_protocol::{
    agents::{Session, Status},
    chat::Bot,
};
use companion_state::{Command, Found, Store, Tab, search};

fn named(id: &str, name: &str) -> Bot {
    Bot { name: name.into(), ..bot(id) }
}

fn titled(id: &str, title: &str, day: u32) -> Session {
    Session { title: title.into(), ..task(id, Status::Stopped, time(day, 0)) }
}

fn names(store: &Store, query: &str) -> Vec<String> {
    search(store, query).into_iter().map(|hit| hit.name).collect()
}

#[test]
fn finds_bots_tasks_projects_settings_and_commands() {
    let store = store(vec![named("b", "Webmaster")], vec![titled("t", "Web fonts", 2)]);
    let found: Vec<_> = search(&store, "web").into_iter().map(|hit| hit.found).collect();
    assert_eq!(found, [Found::Bot("b".into()), Found::Task("t".into()), Found::Project("web".into())]);
    assert_eq!(search(&store, "new bot")[0].found, Found::Command(Command::NewBot));
    assert_eq!(search(&store, "quit")[0].found, Found::Command(Command::Quit));
    assert_eq!(search(&store, "exit")[0].found, Found::Command(Command::Quit));
    assert_eq!(search(&store, "ai acc")[0].found, Found::Settings(Tab::AiAccounts));
    // By what is on the tab, too.
    let theme = &search(&store, "theme")[0];
    assert_eq!((&theme.found, theme.name.as_str()), (&Found::Settings(Tab::Look), "Look"));
}

#[test]
fn the_start_of_a_word_beats_the_middle() {
    let store = store(
        vec![named("a", "Export"), named("b", "My-port list"), named("c", "Porter")],
        vec![titled("t", "Support page", 19), titled("u", "Open port 80", 18)],
    );
    assert_eq!(names(&store, "port"), ["My-port list", "Porter", "Open port 80", "Export", "Support page"]);
}

#[test]
fn case_and_accents_do_not_matter() {
    let store = store(vec![named("a", "Café Zoë"), named("b", "ÉCOLE")], vec![]);
    assert_eq!(names(&store, "cafe ZOE"), ["Café Zoë"]);
    assert_eq!(names(&store, "école"), ["ÉCOLE"]);
    assert_eq!(names(&store, "e\u{301}col"), ["ÉCOLE"]);
}

#[test]
fn every_word_must_be_there_in_any_order() {
    let store = store(vec![], vec![titled("t", "Fix the upload test", 19), titled("u", "Fix fonts", 18)]);
    assert_eq!(names(&store, "upl  fix"), ["Fix the upload test"]);
    assert!(names(&store, "fix nothing").is_empty());
    assert!(names(&store, "   ").is_empty());
}

#[test]
fn symbols_and_emoji_are_text() {
    let store = store(vec![named("a", "Ship 🚀"), named("b", "C++ (help)")], vec![]);
    assert_eq!(names(&store, "🚀"), ["Ship 🚀"]);
    assert_eq!(names(&store, "c++"), ["C++ (help)"]);
    assert_eq!(names(&store, "(h"), ["C++ (help)"]);
}

#[test]
fn old_tasks_are_always_found() {
    let store = store(vec![], vec![titled("t", "Ancient", 1)]);
    assert!(sidebar(&store).projects.is_empty());
    assert_eq!(search(&store, "ancient")[0].found, Found::Task("t".into()));
}

#[test]
fn quit_is_found_only_by_asking_for_it() {
    let store = store(vec![], vec![]);
    for query in ["companion", "comp", "q"] {
        assert!(
            !search(&store, query).iter().any(|hit| hit.found == Found::Command(Command::Quit)),
            "{query}"
        );
    }
}
