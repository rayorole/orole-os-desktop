//! What the owner has looked at.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The value of the setting `companion.seen`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    /// What is older than this counts as looked at.
    since: i64,
    /// The time of the newest answer that was looked at.
    bots: BTreeMap<String, i64>,
    tasks: BTreeMap<String, TaskLook>,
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
        news > self.bots.get(id).map_or(self.since, |seen| self.since.max(*seen))
    }

    /// Whether this changed anything.
    pub(crate) fn look_at_bot(&mut self, id: &str, news: i64) -> bool {
        let new = self.bot_is_new(id, news);
        if new {
            self.bots.insert(id.into(), news);
            self.trim();
        }
        new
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
        for (id, at) in &other.bots {
            let held = self.bots.entry(id.clone()).or_insert(*at);
            *held = (*held).max(*at);
        }
        for (id, look) in &other.tasks {
            let held = self.tasks.entry(id.clone()).or_insert_with(|| look.clone());
            if look.at > held.at {
                *held = look.clone();
            }
        }
        self.trim();
    }

    fn trim(&mut self) {
        while self.bots.len() + self.tasks.len() > Self::MAX {
            let bot = self.bots.iter().min_by_key(|(_, at)| **at).map(|(id, at)| (*at, id.clone()));
            let task =
                self.tasks.iter().min_by_key(|(_, look)| look.at).map(|(id, look)| (look.at, id.clone()));
            let at = match (bot, task) {
                (Some((at, id)), task) if task.as_ref().is_none_or(|task| at <= task.0) => {
                    self.bots.remove(&id);
                    at
                }
                (_, Some((at, id))) => {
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
