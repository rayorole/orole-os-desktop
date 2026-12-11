//! The one place that holds what the daemon said.

use std::collections::{BTreeMap, HashMap};

use bitflags::bitflags;
use companion_protocol::{
    DaemonEvent,
    agents::{Event, Session},
    automations::Approval,
    chat::{Bot, BotAction, BotChange, Message, MessagePage, MessageStatus, Role},
    policy::Pending,
    projects::Project,
    sandbox::Handoff,
    settings::{Setting, Settings},
};
use serde::Deserialize;
use serde_json::Value;

use crate::{
    Chat, Need, Phase, Seen, Sidebar, Target, bots::Bots, chat::Chats, needs::Requests, sidebar, tasks::Tasks,
};

bitflags! {
    /// What has to be drawn again, or, from [`Store::stale`], fetched again.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Changes: u8 {
        const BOTS = 1;
        const TASKS = 1 << 1;
        const PROJECTS = 1 << 2;
        const NEEDS = 1 << 3;
        const SETTINGS = 1 << 4;
        const CHAT = 1 << 5;
    }
}

/// Fetched lists. `None` is a list that was not fetched.
#[derive(Default)]
pub struct Snapshot {
    /// [`Store::revision`] from before the first request was sent.
    pub since: u64,
    /// `chat.bots.list`.
    pub bots: Option<Vec<Bot>>,
    /// `agents.list`, all pages.
    pub tasks: Option<Vec<Session>>,
    /// `projects.list`.
    pub projects: Option<Vec<Project>>,
    /// `policy.pending`.
    pub pending: Option<Vec<Pending>>,
    /// `automations.approvals.list`.
    pub approvals: Option<Vec<Approval>>,
    /// `sandbox.handoff` of every bot with a computer.
    pub handoffs: Option<Vec<Handoff>>,
    /// `settings.list`.
    pub settings: Option<Settings>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum List {
    Bots,
    Tasks,
    Projects,
    Pending,
    Approvals,
    Handoffs,
    Settings,
}

impl List {
    const ALL: [(Self, Changes); 7] = [
        (Self::Bots, Changes::BOTS),
        (Self::Tasks, Changes::TASKS),
        (Self::Projects, Changes::PROJECTS),
        (Self::Pending, Changes::NEEDS),
        (Self::Approvals, Changes::NEEDS),
        (Self::Handoffs, Changes::NEEDS),
        (Self::Settings, Changes::SETTINGS),
    ];
}

/// The state of the app. It has no `Debug`: the settings hold personal data.
///
/// Events and fetched lists cross each other on the way. Every event gets a number, and a list carries the number
/// from before it was asked for, so whatever an event said after that wins over the list.
pub struct Store {
    revision: u64,
    /// Answers to requests from before the link was lost are dropped.
    linked_at: u64,
    /// The lists to fetch, with the revision since when.
    stale: HashMap<List, u64>,
    pub(crate) bots: Bots,
    pub(crate) tasks: Tasks,
    projects: Vec<Project>,
    /// Saved here, with the revision: an older list does not have them yet.
    added: Vec<(Project, u64)>,
    requests: Requests,
    needs: Vec<Need>,
    chats: Chats,
    /// With the revision of the last event.
    settings: BTreeMap<String, (Value, u64)>,
    /// `None` until the settings are there.
    pub(crate) seen: Option<Seen>,
    unsaved: bool,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            revision: 0,
            linked_at: 0,
            stale: List::ALL.map(|(list, _)| (list, 0)).into(),
            bots: Bots::default(),
            tasks: Tasks::default(),
            projects: vec![],
            added: vec![],
            requests: Requests::default(),
            needs: vec![],
            chats: Chats::default(),
            settings: BTreeMap::new(),
            seen: None,
            unsaved: false,
        }
    }
}

impl Store {
    /// Read this before a request, and give it back with the answer.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The lists that have to be fetched. Look again after every event and every load.
    pub fn stale(&self) -> Changes {
        let stale = List::ALL.into_iter().filter(|(list, _)| self.stale.contains_key(list));
        stale.fold(Changes::empty(), |all, (_, change)| all | change)
    }

    pub fn apply(&mut self, event: DaemonEvent, now_ms: i64) -> Changes {
        self.revision += 1;
        let at = self.revision;
        let mut changes = Changes::empty();
        match event {
            DaemonEvent::ChatMessage(message) => {
                self.follow_answer(&message);
                changes.set(Changes::BOTS, self.bots.message(&message, at));
                changes.set(Changes::CHAT, self.chats.put(*message, at));
            }
            DaemonEvent::ChatDelta(delta) => {
                changes.set(Changes::CHAT, self.chats.add(&delta, at));
                return changes;
            }
            DaemonEvent::ChatRun(run) => changes.set(Changes::BOTS, self.bots.run(&run, at)),
            DaemonEvent::ChatBot(change) => changes |= self.bot_changed(&change, at),
            DaemonEvent::AgentUpdated(session) => {
                let id = session.id.clone();
                // The clock may have been set back: only the list can tell.
                if self.tasks.is_late(&session) {
                    self.stale.insert(List::Tasks, at);
                }
                changes.set(Changes::TASKS, self.tasks.update(*session, at));
                self.follow(Some(&id), now_ms);
            }
            DaemonEvent::AgentDelta(delta) => {
                changes.set(Changes::TASKS, self.tasks.add(*delta, at));
                return changes;
            }
            DaemonEvent::AgentEvent(event) => {
                changes.set(Changes::TASKS, self.tasks.event(&event));
                return changes;
            }
            DaemonEvent::AgentRemoved(id) => changes.set(Changes::TASKS, self.tasks.remove(&id.id, at)),
            DaemonEvent::ProjectsChanged(_) => {
                self.stale.insert(List::Projects, at);
            }
            DaemonEvent::PolicyPending(pending) => {
                self.requests.pending(pending.items, at);
                self.stale.remove(&List::Pending);
            }
            DaemonEvent::PolicyResolved(id) => self.requests.answered(id.id),
            DaemonEvent::AutomationRun(run) => {
                if self.requests.run(&run, at) {
                    self.stale.insert(List::Approvals, at);
                }
            }
            DaemonEvent::SandboxHandoff(handoff) => self.requests.handoff(handoff, at),
            DaemonEvent::SettingsChanged(Setting { key, value }) => {
                changes |= Changes::SETTINGS;
                if key == Seen::KEY {
                    changes |= self.merge_seen(&value);
                }
                self.settings.insert(key, (value, at));
            }
            // Read by their own pages, not from here.
            DaemonEvent::ChatMemory(_)
            | DaemonEvent::CallMessage(_)
            | DaemonEvent::CallDelta(_)
            | DaemonEvent::WorktreesChanged(_)
            | DaemonEvent::LlmChanged(_)
            | DaemonEvent::NotificationsChanged(_)
            | DaemonEvent::SandboxStatus(_)
            | DaemonEvent::Unknown { .. } => return changes,
        }
        changes | self.find_needs()
    }

    /// Takes fetched lists. Each replaces what is held, except for what events said since `snapshot.since`.
    pub fn load(&mut self, snapshot: Snapshot, now_ms: i64) -> Changes {
        let since = snapshot.since;
        let mut changes = Changes::empty();
        if since < self.linked_at {
            return changes;
        }
        if let Some(settings) = snapshot.settings {
            changes |= self.loaded(List::Settings, since) | self.load_settings(settings, since, now_ms);
        }
        if let Some(bots) = snapshot.bots {
            self.bots.load(bots, since);
            changes |= self.loaded(List::Bots, since);
        }
        if let Some(tasks) = snapshot.tasks {
            self.tasks.load(tasks, since);
            changes |= self.loaded(List::Tasks, since);
        }
        if let Some(projects) = snapshot.projects {
            self.projects = projects;
            self.added.retain(|(_, at)| *at > since);
            for (project, _) in self.added.clone() {
                self.show_project(project);
            }
            changes |= self.loaded(List::Projects, since);
        }
        if let Some(pending) = snapshot.pending {
            self.requests.load_pending(pending, since);
            self.loaded(List::Pending, since);
        }
        if let Some(approvals) = snapshot.approvals {
            self.requests.load_approvals(approvals, since, now_ms);
            self.loaded(List::Approvals, since);
        }
        if let Some(handoffs) = snapshot.handoffs {
            self.requests.load_handoffs(handoffs, since);
            self.loaded(List::Handoffs, since);
        }
        self.follow(None, now_ms);
        changes | self.find_needs()
    }

    fn loaded(&mut self, list: List, since: u64) -> Changes {
        self.stale.retain(|stale, at| *stale != list || *at > since);
        List::ALL.into_iter().find(|(each, _)| *each == list).map_or(Changes::empty(), |(_, change)| change)
    }

    /// The daemon is gone: what ran may have ended, and events are not sent again. Names and rows stay.
    pub fn link_lost(&mut self) {
        self.revision += 1;
        self.linked_at = self.revision;
        self.stale = List::ALL.map(|(list, _)| (list, self.revision)).into();
        self.bots.link_lost();
        self.tasks.link_lost();
        self.chats.link_lost();
        self.find_needs();
    }

    pub fn sidebar(&self, now_ms: i64, show_older: bool) -> Sidebar {
        self.sidebar_keeping(now_ms, show_older, |_| false)
    }

    /// Also with the older tasks for which `keep` says yes, such as the one that is open.
    pub fn sidebar_keeping(&self, now_ms: i64, show_older: bool, keep: impl Fn(&Target) -> bool) -> Sidebar {
        sidebar::build(self, now_ms, show_older, keep)
    }

    /// Everything that waits for the owner, oldest first.
    pub fn needs(&self) -> &[Need] {
        &self.needs
    }

    pub fn bot(&self, id: &str) -> Option<&Bot> {
        self.bots.get(id).map(|held| &held.bot)
    }

    pub fn task(&self, id: &str) -> Option<&Session> {
        self.tasks.get(id).map(|task| &task.session)
    }

    /// As the daemon orders them: last opened first.
    pub fn projects(&self) -> &[Project] {
        &self.projects
    }

    pub fn setting(&self, key: &str) -> Option<&Value> {
        self.settings.get(key).map(|(value, _)| value)
    }

    /// What a task is doing; `None` when that is not known.
    pub fn phase(&self, id: &str) -> Option<Phase<'_>> {
        self.tasks.phase(id)
    }

    /// Takes the fetched history of a task, for its [`Phase`].
    pub fn load_events(&mut self, events: &[Event], since: u64) -> Changes {
        let mut changes = Changes::empty();
        if since < self.linked_at {
            return changes;
        }
        for event in events {
            changes |= if self.tasks.event(event) { Changes::TASKS } else { Changes::empty() };
        }
        changes
    }

    /// Takes the answer to a save: the bot is there before the list is fetched again.
    pub fn put_bot(&mut self, bot: Bot, since: u64) -> Changes {
        self.revision += 1;
        let put = since >= self.linked_at && self.bots.put(bot, since, self.revision);
        let changes = if put { Changes::BOTS } else { Changes::empty() };
        changes | self.find_needs()
    }

    /// Takes the answer to a save: the project is there before the list is fetched again.
    pub fn put_project(&mut self, project: Project) -> Changes {
        self.revision += 1;
        self.added.retain(|(added, _)| added.id != project.id);
        self.added.push((project.clone(), self.revision));
        self.stale.insert(List::Projects, self.revision);
        self.show_project(project);
        Changes::PROJECTS
    }

    fn show_project(&mut self, project: Project) {
        self.projects.retain(|held| held.id != project.id);
        self.projects.insert(0, project);
    }

    /// Starts to keep the messages of a chat. Fetch its newest page and give it back with the returned revision.
    pub fn open_chat(&mut self, bot: &str) -> u64 {
        self.chats.open(bot, self.revision);
        self.revision
    }

    /// The chat is no longer on screen: forgets what was only read back.
    pub fn close_chat(&mut self, bot: &str) {
        self.chats.close(bot);
    }

    pub fn chat(&self, bot: &str) -> Option<&Chat> {
        self.chats.get(bot)
    }

    /// Takes the newest page of an opened chat.
    pub fn load_messages(&mut self, bot: &str, page: MessagePage, since: u64) -> Changes {
        let loaded = since >= self.linked_at && self.chats.load(bot, page, since);
        if loaded { Changes::CHAT } else { Changes::empty() }
    }

    /// Takes the page that was asked for with `beforeSeq` = `before`.
    pub fn load_older(&mut self, bot: &str, page: MessagePage, before: i64, since: u64) -> Changes {
        let loaded = since >= self.linked_at && self.chats.load_older(bot, page, before, since);
        if loaded { Changes::CHAT } else { Changes::empty() }
    }

    /// The owner sees this bot or task now. Call it again when it changes on screen.
    pub fn look(&mut self, target: &Target, now_ms: i64) -> Changes {
        let Some(seen) = &mut self.seen else { return Changes::empty() };
        let (change, looked) = match target {
            Target::Bot(id) => {
                let held = self.bots.get(id);
                (Changes::BOTS, held.is_some_and(|held| seen.look_at_bot(id, held.news.at)))
            }
            Target::Task(id) => {
                let task = self.tasks.get(id);
                (Changes::TASKS, task.is_some_and(|task| seen.look_at_task(id, &task.step(), now_ms)))
            }
        };
        self.unsaved |= looked;
        if looked { change } else { Changes::empty() }
    }

    /// The setting to save, when the owner looked at something since the last call.
    pub fn save_seen(&mut self) -> Option<Setting> {
        let seen = self.seen.as_ref().filter(|_| self.unsaved)?;
        let value = serde_json::to_value(seen).ok()?;
        self.unsaved = false;
        Some(Setting { key: Seen::KEY.into(), value })
    }

    fn bot_changed(&mut self, change: &BotChange, at: u64) -> Changes {
        let chat = |changed: bool| if changed { Changes::CHAT } else { Changes::empty() };
        match change.action {
            BotAction::Cleared => {
                self.bots.cleared(&change.id, at);
                Changes::BOTS | chat(self.chats.cleared(&change.id, at))
            }
            BotAction::Archived => {
                self.bots.archived(&change.id, at);
                Changes::BOTS | chat(self.chats.remove(&change.id))
            }
            BotAction::Saved | BotAction::Restored | BotAction::Other(_) => {
                self.stale.insert(List::Bots, at);
                Changes::empty()
            }
        }
    }

    /// Keeps the look at a bot right while an answer is made or stopped.
    fn follow_answer(&mut self, message: &Message) {
        let (bot, at) = (message.bot_id.as_str(), message.created_at);
        let answer = message.role == Role::Assistant && message.call_id.is_empty();
        let held = self.bots.get(bot).filter(|_| answer);
        let (Some(seen), Some(held)) = (&mut self.seen, held) else { return };
        self.unsaved |= match message.status {
            MessageStatus::Running if held.is_news(message) => seen.undo_look_at_bot(bot, at),
            // Who stops an answer has seen it. A fetched bot does not say that its last answer was stopped.
            MessageStatus::Canceled => seen.look_at_bot(bot, at),
            _ => false,
        };
    }

    /// Remembers where old tasks are that still work, so that their end is new.
    fn follow(&mut self, only: Option<&str>, now_ms: i64) {
        let Some(seen) = &mut self.seen else { return };
        let follow =
            |task: &&crate::tasks::Task| only.is_none_or(|id| task.session.id == id) && task.active();
        for task in self.tasks.iter().filter(follow) {
            let started = task.session.started_at.unix_ms();
            self.unsaved |= seen.follow_task(&task.session.id, started, &task.step(), now_ms);
        }
    }

    fn load_settings(&mut self, settings: Settings, since: u64, now_ms: i64) -> Changes {
        self.settings.retain(|_, (_, at)| *at > since);
        for (key, value) in settings {
            self.settings.entry(key).or_insert((value, 0));
        }
        let saved = self.setting(Seen::KEY).cloned().unwrap_or_default();
        let changes = self.merge_seen(&saved);
        if self.seen.is_none() {
            self.seen = Some(Seen::starting(now_ms));
            self.unsaved = true;
        }
        changes
    }

    fn merge_seen(&mut self, saved: &Value) -> Changes {
        let Ok(saved) = Seen::deserialize(saved) else {
            self.unsaved = self.seen.is_some();
            return Changes::empty();
        };
        let before = self.seen.clone();
        let seen = self.seen.get_or_insert_with(|| saved.clone());
        seen.merge(&saved);
        self.unsaved = *seen != saved;
        if self.seen == before { Changes::empty() } else { Changes::BOTS | Changes::TASKS }
    }

    /// Makes the list of needs again. Rows whose need came or went change too.
    fn find_needs(&mut self) -> Changes {
        let needs = self.requests.list(&self.bots, &self.tasks);
        if needs == self.needs {
            return Changes::empty();
        }
        let before = std::mem::replace(&mut self.needs, needs);
        let came = self.needs.iter().filter(|need| !before.contains(need));
        let went = before.iter().filter(|need| !self.needs.contains(need));
        came.chain(went).fold(Changes::NEEDS, |changes, need| match need.target {
            Some(Target::Bot(_)) => changes | Changes::BOTS,
            Some(Target::Task(_)) => changes | Changes::TASKS,
            None => changes,
        })
    }
}
