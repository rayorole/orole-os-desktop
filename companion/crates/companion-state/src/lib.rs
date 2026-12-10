//! App state built from daemon snapshots and events. No I/O, no drawing.

mod bots;
mod chat;
mod needs;
mod search;
mod seen;
mod sidebar;
mod store;
mod tasks;

pub use chat::{Chat, MAX_MESSAGES};
pub use needs::{Need, NeedKind};
pub use search::{Command, Found, Hit, Tab, search};
pub use seen::Seen;
pub use sidebar::{Group, HeldOrder, Mark, Row, Sidebar};
pub use store::{Changes, Snapshot, Store};
pub use tasks::Phase;

/// What a sidebar row or a need belongs to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Target {
    Bot(String),
    Task(String),
}

impl Target {
    pub fn id(&self) -> &str {
        match self {
            Self::Bot(id) | Self::Task(id) => id,
        }
    }
}

/// The text on one line, without marks that turn the direction of what stands around it.
fn one_line(text: &str) -> String {
    let turns = |c: char| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let text: String = text.chars().filter(|c| !turns(*c)).collect();
    let words = text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

/// The first of the texts that says something, on one line.
fn first_text(texts: &[&str], otherwise: &str) -> String {
    texts.iter().map(|text| one_line(text)).find(|text| !text.is_empty()).unwrap_or_else(|| otherwise.into())
}

/// The first line that says something, or nothing.
fn first_line(text: &str) -> String {
    text.lines().map(one_line).find(|line| !line.is_empty()).unwrap_or_default()
}
