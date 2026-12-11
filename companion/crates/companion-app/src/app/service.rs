//! A running service that is older than this app: what a restart would stop.

use std::cmp::Ordering;

use companion_client::{LinkState, call};
use companion_protocol::{Empty, RpcError, daemon, sandbox};
use futures::future::join_all;
use gpui_kit::{AppContext, Context, Task};

use super::{App, now_ms};

/// The version of the service that was built with this app.
pub const SERVICE_VERSION: &str = env!("COMPANION_SERVICE_VERSION");

/// What a restart of the service stops, as far as it can tell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Running {
    pub tasks: Vec<String>,
    /// The bots whose computer is on.
    pub computers: Vec<String>,
    pub terminals: i64,
}

impl Running {
    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty() && self.computers.is_empty() && self.terminals == 0
    }
}

/// Whether `running` is an older version than `ours`. A version that cannot be read is never older.
pub fn is_older(running: &str, ours: &str) -> bool {
    match (Version::read(running), Version::read(ours)) {
        (Some(running), Some(ours)) => running.cmp(&ours) == Ordering::Less,
        _ => false,
    }
}

/// The service answers so for a method it does not have, whatever its version says.
pub(super) fn unknown_method(error: &RpcError) -> bool {
    error.is("not_found") && error.message.starts_with("unknown method ")
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Version<'a> {
    numbers: [u64; 3],
    /// A version without a label comes after the same one with a label, such as `-dev`.
    plain: bool,
    label: &'a str,
}

impl<'a> Version<'a> {
    fn read(text: &'a str) -> Option<Self> {
        let text = text.trim().trim_start_matches('v');
        let (numbers, label) = text.split_once('-').unwrap_or((text, ""));
        let mut parts = numbers.split('.').map(|part| part.parse::<u64>().ok());
        let numbers = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(Self { numbers, plain: label.is_empty(), label })
    }
}

impl App {
    /// The version of the running service when it is older than this app.
    pub fn older_service(&self) -> Option<&str> {
        self.older.as_deref()
    }

    /// A build of the same version from before a method was added is older too.
    pub(super) fn lacks_method(&mut self, cx: &mut Context<Self>) {
        if let (None, LinkState::Ready { version, .. }) = (&self.older, &self.link) {
            self.older = Some(version.clone());
            cx.emit(super::AppEvent::Link);
        }
    }

    /// Running code tasks come from the store; computers and terminals are asked.
    pub fn running(&self, cx: &mut Context<Self>) -> Task<Running> {
        let sidebar = self.store.sidebar(now_ms(), true);
        let live = |id: &str| self.store.task(id).is_some_and(|task| task.live);
        let tasks = sidebar.projects.iter().flat_map(|group| &group.rows);
        let tasks = tasks.filter(|row| live(row.target.id())).map(|row| row.name.clone()).collect();
        let bots = sidebar.bots.iter().filter_map(|row| self.store.bot(row.target.id()));
        let bots: Vec<_> =
            bots.filter(|bot| bot.config.computer).map(|bot| (bot.id.clone(), bot.name.clone())).collect();
        let daemon = self.daemon.clone();
        cx.background_spawn(async move {
            let asked = bots.into_iter().map(|(bot_id, name)| {
                let daemon = daemon.clone();
                async move {
                    let status = call::<sandbox::StatusGet>(&*daemon, sandbox::BotRef { bot_id }).await;
                    let on = [sandbox::State::Running, sandbox::State::Starting];
                    status.is_ok_and(|status| on.contains(&status.state)).then_some(name)
                }
            });
            let computers = join_all(asked).await.into_iter().flatten().collect();
            let terminals =
                call::<daemon::HealthGet>(&*daemon, Empty {}).await.map_or(0, |health| health.terminals);
            Running { tasks, computers, terminals }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_lower_version_is_older() {
        assert!(is_older("0.4.3", "0.4.4-dev"));
        assert!(is_older("0.4.4-dev", "0.4.4"));
        assert!(is_older("0.9.9", "1.0.0"));
        assert!(is_older("v0.4.3", "0.4.4"));
        assert!(!is_older("0.4.4-dev", "0.4.4-dev"));
        assert!(!is_older("0.4.4", "0.4.4-dev"));
        assert!(!is_older("0.10.0", "0.9.0"), "numbers, not letters");
        for unknown in ["", "fake", "1.2", "1.2.3.4", "x.y.z"] {
            assert!(!is_older(unknown, "0.4.4"), "{unknown}");
            assert!(!is_older("0.4.4", unknown), "{unknown}");
        }
    }
}
