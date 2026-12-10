//! Bots, with what their messages and runs say about them.

use std::collections::HashMap;

use companion_protocol::chat::{Bot, Message, MessagePreview, MessageStatus, PartKind, Role, RunState};

use crate::one_line;

const PREVIEW: usize = 200;

/// The bots of the daemon, and those that only events have told of so far.
#[derive(Default)]
pub(crate) struct Bots {
    held: HashMap<String, Held>,
}

#[derive(Default)]
pub(crate) struct Held {
    pub bot: Bot,
    /// Not archived, and known from more than events.
    listed: bool,
    // The revision of the last event about each of these.
    run_at: u64,
    message_at: u64,
    saved_at: u64,
    archived_at: u64,
    /// An answer is being made. `Bot::running` is also true for a paused queue.
    pub working: bool,
    /// The time of the newest finished answer, 0 when the owner wrote after it.
    pub news: i64,
    /// That answer is an error.
    pub failed: bool,
    /// What the last message asks, when an event told.
    question: String,
}

impl Held {
    pub fn activity(&self) -> i64 {
        self.bot.last_message.as_ref().map_or(self.bot.created_at, |last| last.at)
    }

    /// The question that waits for the owner, and since when.
    pub fn asks(&self) -> Option<(&str, i64)> {
        let last = self.bot.last_message.as_ref().filter(|last| last.awaiting && !self.working)?;
        Some((if self.question.is_empty() { &last.text } else { &self.question }, last.at))
    }

    /// Everything the rest of the app draws from a run or a message.
    fn visible(&self) -> impl PartialEq + use<> {
        let awaiting = self.bot.last_message.as_ref().is_some_and(|last| last.awaiting);
        let run = (self.working, self.bot.running, self.bot.paused);
        (self.activity(), run, self.news, self.failed, awaiting)
    }

    fn message(&mut self, message: &Message, at: u64) {
        let assistant = message.role == Role::Assistant;
        if assistant {
            match message.status {
                MessageStatus::Running => {
                    (self.working, self.bot.running) = (true, true);
                    self.run_at = at;
                }
                MessageStatus::Complete | MessageStatus::Incomplete | MessageStatus::Error
                    if message.created_at >= self.news =>
                {
                    self.news = message.created_at;
                    self.failed = message.status == MessageStatus::Error;
                    self.message_at = at;
                }
                _ => {}
            }
        } else if message.author == "user" && message.created_at > self.news {
            (self.news, self.failed) = (0, false);
        }

        if self.bot.last_message.as_ref().is_some_and(|last| last.at > message.created_at) {
            return;
        }
        let asked = message.parts.iter().rfind(|part| part.kind == PartKind::Question);
        self.question = asked.map(|part| one_line(&part.text)).unwrap_or_default();
        self.bot.last_message = Some(MessagePreview {
            role: message.role.clone(),
            text: preview(message),
            at: message.created_at,
            awaiting: assistant && asked.is_some(),
        });
        self.message_at = at;
    }

    /// Takes a fetched bot, but keeps what events said since the fetch began.
    fn take(&mut self, mut bot: Bot, since: u64) {
        if self.run_at > since {
            (bot.running, bot.paused) = (self.bot.running, self.bot.paused);
        } else {
            // With a paused queue the list cannot say whether an answer is still being made.
            self.working = bot.running && (!bot.paused || self.working);
        }
        // After a clear there is none; otherwise the event may have been about an older message.
        let time = |bot: &Bot| bot.last_message.as_ref().map(|last| last.at);
        let newest = time(&self.bot).is_none_or(|held| Some(held) >= time(&bot));
        if self.message_at > since && newest {
            bot.last_message = self.bot.last_message.take();
        } else {
            if bot.last_message != self.bot.last_message {
                self.question.clear();
            }
            match &bot.last_message {
                Some(last) if last.role != Role::Assistant => (self.news, self.failed) = (0, false),
                Some(last) if !self.working && last.at != self.news => {
                    (self.news, self.failed) = (last.at, false);
                }
                Some(_) => {}
                None => (self.news, self.failed) = (0, false),
            }
        }
        self.bot = bot;
        self.listed = true;
    }
}

impl Bots {
    pub fn get(&self, id: &str) -> Option<&Held> {
        self.held.get(id).filter(|held| held.listed)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Held> {
        self.held.values().filter(|held| held.listed)
    }

    /// Whether the app has to draw something again.
    pub fn run(&mut self, run: &RunState, at: u64) -> bool {
        self.change(&run.bot_id, |held| {
            (held.bot.running, held.bot.paused) = (run.running, run.paused);
            (held.working, held.run_at) = (run.running, at);
        })
    }

    /// Whether the app has to draw something again.
    pub fn message(&mut self, message: &Message, at: u64) -> bool {
        // What is said in a call is not part of the chat.
        message.call_id.is_empty() && self.change(&message.bot_id, |held| held.message(message, at))
    }

    fn change(&mut self, id: &str, change: impl FnOnce(&mut Held)) -> bool {
        // The preview in the bot builder is not a bot.
        if id.is_empty() || id.starts_with("draft:") {
            return false;
        }
        let held = self.held.entry(id.into()).or_default();
        let before = held.visible();
        change(held);
        held.listed && held.visible() != before
    }

    pub fn cleared(&mut self, id: &str, at: u64) {
        let held = self.held.entry(id.into()).or_default();
        held.bot.last_message = None;
        (held.news, held.failed, held.message_at) = (0, false, at);
    }

    pub fn archived(&mut self, id: &str, at: u64) {
        self.held.insert(id.into(), Held { archived_at: at, ..Held::default() });
    }

    /// Takes the answer to a save.
    pub fn put(&mut self, bot: Bot, since: u64, at: u64) -> bool {
        let held = self.held.entry(bot.id.clone()).or_default();
        if held.archived_at > since {
            return false;
        }
        held.take(bot, since);
        held.saved_at = at;
        true
    }

    pub fn load(&mut self, list: Vec<Bot>, since: u64) {
        let mut before = std::mem::take(&mut self.held);
        for mut bot in list {
            let id = bot.id.clone();
            let mut held = before.remove(&id).unwrap_or_default();
            if held.archived_at <= since {
                if held.saved_at > since {
                    let (running, paused, last) = (bot.running, bot.paused, bot.last_message.take());
                    bot = Bot { running, paused, last_message: last, ..held.bot.clone() };
                }
                held.take(bot, since);
            }
            self.held.insert(id, held);
        }
        before.retain(|_, held| {
            let touched = held.run_at.max(held.message_at).max(held.saved_at).max(held.archived_at);
            held.listed &= held.saved_at > since;
            touched > since
        });
        self.held.extend(before);
    }

    pub fn link_lost(&mut self) {
        for held in self.held.values_mut() {
            (held.working, held.bot.running) = (false, false);
        }
    }
}

fn preview(message: &Message) -> String {
    let said = |kind: &PartKind| matches!(kind, PartKind::Text | PartKind::Report | PartKind::Question);
    let parts = message.parts.iter().filter(|part| !part.hidden && said(&part.kind));
    let mut text = one_line(&parts.map(|part| part.text.as_str()).collect::<Vec<_>>().join(" "));
    if text.is_empty() {
        let file = message.parts.iter().find(|part| part.kind == PartKind::Attachment);
        text = file
            .map_or_else(|| one_line(&message.error), |file| one_line(&format!("Attachment: {}", file.name)));
    }
    if let Some((end, _)) = text.char_indices().nth(PREVIEW) {
        text.truncate(end);
        text.push('…');
    }
    text
}
