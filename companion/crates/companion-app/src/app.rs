//! The state of the app and where the owner is in it. Only this calls the daemon.

mod accounts;
mod lists;
mod new;
mod requests;
mod rows;
mod search;
mod service;
mod ui_settings;

use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use async_channel::Receiver;
use companion_client::{ClientEvent, Daemon, LinkState, NOT_SENT, call};
use companion_protocol::{DaemonEvent, Method, RpcError, settings};
use companion_state::{Changes, Store, Tab, Target};
use gpui_kit::{AppContext, Context, Entity, EventEmitter, Global, Task};
use serde_json::Value;

pub use accounts::{Accounts, Agents};
pub use new::{NewTask, NotSent};
pub use requests::Request;
pub use rows::Done;
pub use service::{Running, SERVICE_VERSION, is_older};
pub use ui_settings::{HomeScene, UiSettings};

/// After each batch of events the window gets time to draw.
const FRAME: Duration = Duration::from_millis(16);
/// The most time a batch takes from the window.
const BATCH: Duration = Duration::from_millis(4);
const RETRY: Duration = Duration::from_secs(3);
const SAVE: Duration = Duration::from_millis(800);
const PLACES: usize = 50;

/// What the main part of the window shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Home,
    Bot(String),
    Task(String),
    NewBot,
    Page(Page),
}

/// What Home starts when it opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Start {
    #[default]
    Bot,
    Task,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Automations,
    AppsAndSkills,
    Settings(Tab),
}

/// Subscribe to this and draw only what it names. The app never calls `notify` itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppEvent {
    Data(Changes),
    Route,
    Link,
    /// The chosen theme, light and dark, the sidebar, or what Home remembers.
    Ui,
    /// The AI accounts, or the agents and models for code tasks.
    Accounts,
}

pub struct App {
    daemon: Arc<dyn Daemon>,
    store: Store,
    link: LinkState,
    /// Counts the links, so that an answer from an older one is known.
    links: u64,
    /// The version of the running service, when that is older than this app.
    older: Option<String>,
    loading: Changes,
    loaded: Changes,
    route: Route,
    start: Start,
    places: Vec<Route>,
    in_front: bool,
    ui: UiSettings,
    /// What the service had when it was read last.
    stored_ui: UiSettings,
    /// Changes from before it was read for the first time.
    early: Vec<ChangeUi>,
    /// Settings to save, by key.
    unsaved: BTreeMap<&'static str, Value>,
    /// A save is on its way.
    saving: bool,
    /// Saves of the look that were sent, and those that were answered.
    ui_sent: u64,
    ui_answered: u64,
    accounts: accounts::State,
    _events: Task<()>,
}

type ChangeUi = Box<dyn Fn(&mut UiSettings)>;

impl EventEmitter<AppEvent> for App {}

struct TheApp(Entity<App>);

impl Global for TheApp {}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as i64)
}

impl App {
    /// The one app of this process. [`App::install`] made it.
    pub fn get(cx: &gpui_kit::App) -> Entity<Self> {
        cx.global::<TheApp>().0.clone()
    }

    pub fn install(
        daemon: Arc<dyn Daemon>,
        events: Receiver<ClientEvent>,
        cx: &mut gpui_kit::App,
    ) -> Entity<Self> {
        let app = cx.new(|cx| Self::new(daemon, events, cx));
        cx.set_global(TheApp(app.clone()));
        app
    }

    pub fn new(daemon: Arc<dyn Daemon>, events: Receiver<ClientEvent>, cx: &mut Context<Self>) -> Self {
        let queue = cx.spawn(async move |this, cx| {
            while let Ok(first) = events.recv().await {
                let taken = this.update(cx, |this, cx| {
                    let next = std::iter::once(first).chain(std::iter::from_fn(|| events.try_recv().ok()));
                    this.take(next, cx);
                });
                if taken.is_err() {
                    break;
                }
                cx.background_executor().timer(FRAME).await;
            }
        });
        cx.on_app_quit(|this, cx| {
            let saves = this.save_all(cx);
            async move { drop(saves.await) }
        })
        .detach();
        let mut this = Self {
            link: daemon.link(),
            daemon,
            store: Store::default(),
            links: 0,
            older: None,
            loading: Changes::empty(),
            loaded: Changes::empty(),
            route: Route::default(),
            start: Start::default(),
            places: vec![],
            in_front: false,
            ui: UiSettings::default(),
            stored_ui: UiSettings::default(),
            early: vec![],
            unsaved: BTreeMap::new(),
            saving: false,
            ui_sent: 0,
            ui_answered: 0,
            accounts: accounts::State::default(),
            _events: queue,
        };
        this.fetch(cx);
        this
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn link(&self) -> &LinkState {
        &self.link
    }

    /// Whether these lists were fetched at least once. Until then an empty list says nothing.
    pub fn loaded(&self, lists: Changes) -> bool {
        self.loaded.contains(lists)
    }

    pub fn route(&self) -> &Route {
        &self.route
    }

    /// What was asked for with [`App::go_home`].
    pub fn start(&self) -> Start {
        self.start
    }

    pub fn ui(&self) -> &UiSettings {
        &self.ui
    }

    /// The bot or task on screen.
    pub fn target(&self) -> Option<Target> {
        match &self.route {
            Route::Bot(id) => Some(Target::Bot(id.clone())),
            Route::Task(id) => Some(Target::Task(id.clone())),
            _ => None,
        }
    }

    pub fn go(&mut self, route: Route, cx: &mut Context<Self>) {
        if route == self.route {
            return;
        }
        let left = std::mem::replace(&mut self.route, route);
        self.places.push(left);
        if self.places.len() > PLACES {
            self.places.remove(0);
        }
        self.arrived(cx);
    }

    pub fn go_home(&mut self, start: Start, cx: &mut Context<Self>) {
        let other = std::mem::replace(&mut self.start, start) != start;
        if self.route != Route::Home {
            self.go(Route::Home, cx);
        } else if other {
            cx.emit(AppEvent::Route);
        }
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        if let Some(route) = self.places.pop() {
            self.route = route;
            self.arrived(cx);
        }
    }

    fn arrived(&mut self, cx: &mut Context<Self>) {
        cx.emit(AppEvent::Route);
        self.changed(Changes::empty(), cx);
    }

    /// What is on screen counts as seen only while the window is in front.
    pub fn set_in_front(&mut self, in_front: bool, cx: &mut Context<Self>) {
        self.in_front = in_front;
        self.changed(Changes::empty(), cx);
    }

    /// Shown at once, saved a moment later. Before the stored look is known, `change` is made again to that one.
    pub fn change_ui(&mut self, change: impl Fn(&mut UiSettings) + 'static, cx: &mut Context<Self>) {
        let mut ui = self.ui.clone();
        change(&mut ui);
        let changed = self.show_ui(ui, cx);
        if !self.loaded(Changes::SETTINGS) {
            self.early.push(Box::new(change));
        } else if changed {
            self.save_ui(cx);
        }
    }

    /// Whether this is another look.
    fn show_ui(&mut self, ui: UiSettings, cx: &mut Context<Self>) -> bool {
        let changed = ui != self.ui;
        if changed {
            self.ui = ui;
            cx.emit(AppEvent::Ui);
        }
        changed
    }

    fn save_ui(&mut self, cx: &mut Context<Self>) {
        if let Ok(value) = serde_json::to_value(&self.ui) {
            self.save_soon(UiSettings::KEY, value, cx);
        }
    }

    /// After a list that was asked for once the last save was answered: a look it lacks never arrived.
    fn save_ui_again(&mut self, cx: &mut Context<Self>) {
        if self.early.is_empty() && !self.saving_ui() && self.ui != self.stored_ui {
            self.save_ui(cx);
        }
    }

    /// Whether a look is still to be saved, or its save was not answered yet.
    fn saving_ui(&self) -> bool {
        self.unsaved.contains_key(UiSettings::KEY) || self.ui_sent != self.ui_answered
    }

    /// Takes over what the service has. Another setting that changes is no reason to: ours may still be on its way.
    fn read_ui(&mut self, cx: &mut Context<Self>) {
        let mut ui = UiSettings::read(self.store.setting(UiSettings::KEY));
        let same = ui == self.stored_ui;
        self.stored_ui = ui.clone();
        if self.saving_ui() {
            return;
        }
        let early = std::mem::take(&mut self.early);
        if same && early.is_empty() {
            return;
        }
        early.iter().for_each(|change| change(&mut ui));
        self.show_ui(ui, cx);
        if self.ui != self.stored_ui {
            self.save_ui(cx);
        }
    }

    /// Back to a theme that can be read. Light and dark stay as they are.
    pub fn reset_theme(&mut self, cx: &mut Context<Self>) {
        self.change_ui(|ui| ui.theme = UiSettings::default().theme, cx);
    }

    /// Starts the service again, also after it was given up.
    pub fn restart_daemon(&self) {
        self.daemon.restart();
    }

    /// Methods of the app use this; views call those methods.
    fn call<M: Method>(&self, params: M::Params, cx: &gpui_kit::App) -> Task<Result<M::Result, RpcError>>
    where
        M::Params: Send + 'static,
        M::Result: Send + 'static,
    {
        let daemon = self.daemon.clone();
        cx.background_spawn(async move { call::<M>(&*daemon, params).await })
    }

    fn ready(&self) -> bool {
        matches!(self.link, LinkState::Ready { .. })
    }

    fn take(&mut self, events: impl Iterator<Item = ClientEvent>, cx: &mut Context<Self>) {
        let (start, now) = (Instant::now(), now_ms());
        let mut changes = Changes::empty();
        for event in events {
            match event {
                ClientEvent::Daemon(DaemonEvent::LlmChanged(_)) => self.accounts_changed(cx),
                ClientEvent::Daemon(event) => changes |= self.store.apply(event, now),
                ClientEvent::Link(link) => changes |= self.linked(link, cx),
            }
            if start.elapsed() > BATCH {
                break;
            }
        }
        self.changed(changes, cx);
    }

    fn linked(&mut self, link: LinkState, cx: &mut Context<Self>) -> Changes {
        let was_ready = self.ready();
        if let LinkState::Ready { version, .. } = &link {
            self.older = is_older(version, SERVICE_VERSION).then(|| version.clone());
        }
        self.link = link;
        cx.emit(AppEvent::Link);
        if self.ready() && !self.unsaved.is_empty() {
            self.save_later(cx);
        }
        if self.ready() {
            self.accounts_changed(cx);
        }
        if !was_ready {
            return Changes::empty();
        }
        self.links += 1;
        self.loading = Changes::empty();
        self.store.link_lost();
        // Nothing is known to run any more.
        Changes::BOTS | Changes::TASKS | Changes::NEEDS | Changes::CHAT
    }

    /// After every change to the store: looks at what is on screen, tells the views, and fetches what is missing.
    fn changed(&mut self, mut changes: Changes, cx: &mut Context<Self>) {
        if let Some(target) = self.target().filter(|_| self.in_front) {
            changes |= self.store.look(&target, now_ms());
        }
        if let Some(seen) = self.store.save_seen() {
            self.save_soon("companion.seen", seen.value, cx);
        }
        if self.loaded(Changes::SETTINGS) && (changes.contains(Changes::SETTINGS) || !self.early.is_empty()) {
            self.read_ui(cx);
        }
        if !changes.is_empty() {
            cx.emit(AppEvent::Data(changes));
        }
        self.fetch(cx);
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        if !self.ready() {
            return;
        }
        let mut due = self.store.stale() - self.loading;
        // Which bots have a computer is in their list.
        if (self.store.stale() | self.loading).contains(Changes::BOTS) {
            due.remove(Changes::NEEDS);
        }
        for list in due.iter() {
            self.fetch_list(list, cx);
        }
    }

    fn fetch_list(&mut self, list: Changes, cx: &mut Context<Self>) {
        self.loading |= list;
        let (daemon, since, link) = (self.daemon.clone(), self.store.revision(), self.links);
        let settled = (list == Changes::SETTINGS && !self.saving_ui()).then_some(self.ui_sent);
        let computers = if list == Changes::NEEDS { self.computers() } else { vec![] };
        let asked = cx.background_spawn(async move { lists::fetch(&*daemon, list, computers, since).await });
        cx.spawn(async move |this, cx| {
            let got = asked.await;
            if got.is_err() {
                cx.background_executor().timer(RETRY).await;
            }
            let _ = this.update(cx, |this, cx| {
                if this.links != link {
                    return;
                }
                this.loading -= list;
                let listed = got.is_ok() && settled == Some(this.ui_sent);
                let changes = match got {
                    Ok(snapshot) => {
                        this.loaded |= list;
                        this.store.load(snapshot, now_ms())
                    }
                    Err(_) => Changes::empty(),
                };
                this.changed(changes, cx);
                if listed {
                    this.save_ui_again(cx);
                }
            });
        })
        .detach();
    }

    /// The bots that have a computer.
    fn computers(&self) -> Vec<String> {
        let rows = self.store.sidebar(now_ms(), false).bots.into_iter();
        let has = |id: &String| self.store.bot(id).is_some_and(|bot| bot.config.computer);
        rows.map(|row| row.target.id().to_owned()).filter(has).collect()
    }

    fn save_soon(&mut self, key: &'static str, value: Value, cx: &mut Context<Self>) {
        self.unsaved.insert(key, value);
        self.save_later(cx);
    }

    /// Counted from the first change, so that a steady stream of them is saved too.
    fn save_later(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.saving, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE).await;
            let Ok((ui, saves)) = this.update(cx, |this, cx| {
                this.saving = false;
                (this.unsaved.contains_key(UiSettings::KEY), this.save_all(cx))
            }) else {
                return;
            };
            let not_sent = saves.await;
            let _ = this.update(cx, |this, cx| {
                this.ui_answered += u64::from(ui);
                // They go out with the next link, unless something newer takes their place.
                for (key, value) in not_sent {
                    this.unsaved.entry(key).or_insert(value);
                }
                if this.ready() && !this.unsaved.is_empty() {
                    this.save_later(cx);
                }
            });
        })
        .detach();
    }

    /// Gives what was not sent. What may have arrived is never sent twice.
    fn save_all(&mut self, cx: &mut Context<Self>) -> Task<Vec<(&'static str, Value)>> {
        self.ui_sent += u64::from(self.unsaved.contains_key(UiSettings::KEY));
        let saves: Vec<_> = std::mem::take(&mut self.unsaved)
            .into_iter()
            .map(|(key, value)| {
                let setting = settings::Setting { key: key.into(), value: value.clone() };
                (key, value, self.call::<settings::Set>(setting, cx))
            })
            .collect();
        cx.background_spawn(async move {
            let mut not_sent = vec![];
            for (key, value, save) in saves {
                if save.await.is_err_and(|error| error.is(NOT_SENT)) {
                    not_sent.push((key, value));
                }
            }
            not_sent
        })
    }
}
