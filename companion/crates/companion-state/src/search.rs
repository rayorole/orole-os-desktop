//! Search in what the app already has. Messages are searched by the daemon.

use std::cmp::Reverse;

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::{
    Store,
    sidebar::{bot_name, project_name},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub found: Found,
    /// One line, as in the sidebar.
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    Bot(String),
    Task(String),
    Project(String),
    Settings(Tab),
    Command(Command),
}

/// A tab of the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    General,
    Look,
    AiAccounts,
    Permissions,
    Notifications,
    Help,
}

impl Tab {
    pub const ALL: [Self; 6] =
        [Self::General, Self::Look, Self::AiAccounts, Self::Permissions, Self::Notifications, Self::Help];

    pub fn name(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Look => "Look",
            Self::AiAccounts => "AI accounts",
            Self::Permissions => "Permissions",
            Self::Notifications => "Notifications",
            Self::Help => "Help",
        }
    }

    /// What is on it.
    fn words(self) -> &'static str {
        match self {
            Self::General => "open when windows starts motion animation voice typing dictation",
            Self::Look => "theme dark light colour color font text size",
            Self::AiAccounts => "claude chatgpt grok openrouter sign in out api key model provider",
            Self::Permissions => "this pc apps ask first full access always allowed",
            Self::Notifications => "replied finished failed phone ntfy",
            Self::Help => "version update support details logs notes",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    New,
    NewBot,
    NewTask,
    Automations,
    AppsAndSkills,
    Settings,
    /// Ends the app, also where it has no icon in the tray.
    Quit,
}

impl Command {
    pub const ALL: [Self; 7] = [
        Self::New,
        Self::NewBot,
        Self::NewTask,
        Self::Automations,
        Self::AppsAndSkills,
        Self::Settings,
        Self::Quit,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::NewBot => "New bot",
            Self::NewTask => "New code task",
            Self::Automations => "Automations",
            Self::AppsAndSkills => "Apps and skills",
            Self::Settings => "Settings",
            Self::Quit => "Quit Companion",
        }
    }

    /// What finds it. Quit only by asking for it, with at least two letters, so that a search for
    /// "companion" or a stray "q" never offers it first.
    fn found_by(self, query: &[&str]) -> Option<u8> {
        match self {
            Self::Quit if query.iter().any(|word| word.chars().count() < 2) => None,
            Self::Quit => rank(query, "quit exit", ""),
            _ => rank(query, &fold(self.name()), ""),
        }
    }
}

/// Everything with all words of the query, best first. Case and accents do not matter.
pub fn search(store: &Store, query: &str) -> Vec<Hit> {
    let query = fold(query);
    let query: Vec<&str> = query.split_whitespace().collect();
    if query.is_empty() {
        return vec![];
    }
    let mut hits = vec![];
    let mut look = |found: Found, name: String, words: &str| {
        if let Some(rank) = rank(&query, &fold(&name), words) {
            hits.push((rank, Hit { found, name }));
        }
    };

    let mut bots: Vec<_> = store.bots.iter().map(|held| (held, bot_name(&held.bot.name))).collect();
    bots.sort_by_cached_key(|(held, name)| {
        (Reverse(held.activity()), name.to_lowercase(), held.bot.id.clone())
    });
    for (held, name) in bots {
        look(Found::Bot(held.bot.id.clone()), name, "");
    }
    let mut tasks: Vec<_> = store.tasks.iter().filter(|task| task.shown()).collect();
    tasks.sort_by_key(|task| (Reverse(task.session.started_at), &task.session.id));
    for task in tasks {
        look(Found::Task(task.session.id.clone()), task.name(), "");
    }
    for project in store.projects() {
        look(Found::Project(project.id.clone()), project_name(project), "");
    }
    for tab in Tab::ALL {
        look(Found::Settings(tab), tab.name().into(), tab.words());
    }
    for command in Command::ALL {
        if let Some(rank) = command.found_by(&query) {
            hits.push((rank, Hit { found: Found::Command(command), name: command.name().into() }));
        }
    }

    hits.sort_by_key(|(rank, _)| *rank);
    hits.into_iter().map(|(_, hit)| hit).collect()
}

/// 0 when every word of the query starts a word of the name, 1 when it is there in another way.
fn rank(query: &[&str], name: &str, words: &str) -> Option<u8> {
    let mut rank = 0;
    for word in query {
        if !starts_word(name, word) {
            if !name.contains(word) && !starts_word(words, word) {
                return None;
            }
            rank = 1;
        }
    }
    Some(rank)
}

fn starts_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| !text[..at].ends_with(char::is_alphanumeric))
}

fn fold(text: &str) -> String {
    text.to_lowercase().nfd().filter(|c| !is_combining_mark(*c)).collect()
}
