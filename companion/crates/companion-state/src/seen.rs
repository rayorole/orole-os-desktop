//! What the owner has looked at.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The value of the setting `companion.seen`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    /// What is older than this counts as looked at.
    since: i64,
    bots: BTreeMap<String, BotLook>,
    tasks: BTreeMap<String, TaskLook>,
}

/// How far the answers of a bot were looked at. The greater of two looks is the later one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct BotLook {
    /// How often a look was undone.
    undone: u32,
    /// The time of the newest answer that was looked at.
    at: i64,
}

/// How far a task was at the last look. Its times also move when nothing happened, so they cannot tell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct TaskLook {
    at: i64,
    step: String,
}

impl Seen {
    pub(crate) const KEY: &'static str = "companion.seen";
    const MAX: usize = 500;

    /// The first start: nothing from before it is new.
    pub(crate) fn starting(now_ms: i64) -> Self {
        Self { since: now_ms, bots: BTreeMap::new(), tasks: BTreeMap::new() }
    }

    pub(crate) fn bot_is_new(&self, id: &str, news: i64) -> bool {
        news > self.bots.get(id).map_or(self.since, |look| look.at)
    }

    /// Whether this changed anything.
    pub(crate) fn look_at_bot(&mut self, id: &str, news: i64) -> bool {
        let new = self.bot_is_new(id, news);
        if new {
            self.bots.entry(id.into()).or_default().at = news;
            self.trim();
        }
        new
    }

    /// This answer is being made, so nobody saw its end. One that is made again keeps the time it had.
    /// Whether this changed anything.
    pub(crate) fn undo_look_at_bot(&mut self, id: &str, answer: i64) -> bool {
        let looked = !self.bot_is_new(id, answer);
        if looked {
            let look = self.bots.entry(id.into()).or_default();
            *look = BotLook { undone: look.undone.saturating_add(1), at: answer - 1 };
            self.trim();
        }
        looked
    }

    pub(crate) fn task_is_new(&self, id: &str, started_ms: i64, step: &str) -> bool {
        self.tasks.get(id).map_or(started_ms > self.since, |look| look.step != step)
    }

    /// Whether this changed anything.
    pub(crate) fn look_at_task(&mut self, id: &str, step: &str, now_ms: i64) -> bool {
        let changed = self.tasks.get(id).is_none_or(|look| look.step != step);
        if changed {
            self.tasks.insert(id.into(), TaskLook { at: now_ms, step: step.into() });
            self.trim();
        }
        changed
    }

    /// An old task that still works: without a look, its end would count as old too.
    pub(crate) fn follow_task(&mut self, id: &str, started_ms: i64, step: &str, now_ms: i64) -> bool {
        started_ms <= self.since && !self.tasks.contains_key(id) && self.look_at_task(id, step, now_ms)
    }

    /// Takes the later look of both.
    pub(crate) fn merge(&mut self, other: &Self) {
        self.since = self.since.max(other.since);
        for (id, look) in &other.bots {
            let held = self.bots.entry(id.clone()).or_insert(*look);
            *held = (*held).max(*look);
        }
        for (id, look) in &other.tasks {
            let held = self.tasks.entry(id.clone()).or_insert_with(|| look.clone());
            if look.at > held.at {
                *held = look.clone();
            }
        }
        self.trim();
    }

    /// Forgets the oldest looks. Those that were undone go last: `since` cannot stand in for them.
    fn trim(&mut self) {
        while self.bots.len() + self.tasks.len() > Self::MAX {
            let bot = self.bots.iter().map(|(id, look)| (look.undone > 0, look.at, id)).min();
            let task = self.tasks.iter().map(|(id, look)| (false, look.at, id)).min();
            let at = match (bot, task) {
                (Some((undone, at, id)), task)
                    if task.is_none_or(|task| (undone, at) <= (task.0, task.1)) =>
                {
                    let id = id.clone();
                    self.bots.remove(&id);
                    at
                }
                (_, Some((_, at, id))) => {
                    let id = id.clone();
                    self.tasks.remove(&id);
                    at
                }
                _ => return,
            };
            // A forgotten look must not make its row new again.
            self.since = self.since.max(at);
        }
    }
}
