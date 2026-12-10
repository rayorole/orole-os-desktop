//! The rows of the sidebar and their order.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
};

use companion_protocol::{
    agents::{ReviewState, Session, Status},
    projects::Project,
};

use crate::{Store, Target, first_text, one_line, tasks::Task};

/// Tasks that moved in this time are shown without "Show older".
const RECENT_MS: i64 = 14 * 24 * 60 * 60 * 1000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sidebar {
    pub bots: Vec<Row>,
    /// The projects with at least one task to show.
    pub projects: Vec<Group>,
    /// There are tasks that only "Show older" shows.
    pub has_older: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// The project's id, or the machine and folder of tasks without a project.
    pub id: String,
    pub name: String,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub target: Target,
    /// One line, never empty.
    pub name: String,
    pub mark: Mark,
    pub pinned: bool,
}

/// The one mark of a row: the highest wins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    #[default]
    None,
    /// Something happened since the owner looked.
    New,
    Working,
    /// It failed, and the owner has not looked since.
    Failed,
    NeedsYou,
}

pub(crate) fn build(store: &Store, now_ms: i64, show_older: bool, keep: impl Fn(&Target) -> bool) -> Sidebar {
    let waiting: HashSet<&Target> = store.needs().iter().filter_map(|need| need.target.as_ref()).collect();
    let mut sidebar = Sidebar { bots: bots(store, &waiting), ..Sidebar::default() };

    let mut groups: BTreeMap<_, (_, Vec<_>)> = BTreeMap::new();
    let projects = Projects::new(store.projects());
    for task in store.tasks.iter().filter(|task| task.shown()) {
        let row = task_row(store, task, &waiting);
        let discarded = task.session.review == ReviewState::Discarded;
        let recent = now_ms - task.session.updated_at.unix_ms() <= RECENT_MS;
        let shown =
            row.mark == Mark::NeedsYou || !discarded && (recent || row.pinned || row.mark != Mark::None);
        let shown = shown || !show_older && keep(&row.target);
        sidebar.has_older |= !shown;
        if shown || show_older {
            let (id, name) = projects.of(&task.session);
            groups.entry(id).or_insert_with(|| (name, vec![])).1.push((task, row));
        }
    }

    // By start and not by the last change, or working tasks would keep swapping places.
    let start = |task: &Task| Reverse(task.session.started_at);
    let calm = |row: &Row| row.mark != Mark::NeedsYou;
    let mut sorted = vec![];
    for (id, (name, mut rows)) in groups {
        let key = rows.iter().map(|(task, row)| (calm(row), start(task)));
        let place = (key.clone().map(|key| key.0).min(), key.map(|key| key.1).min());
        rows.sort_by_key(|(task, row)| (calm(row), !row.pinned, start(task), task.session.id.clone()));
        sorted.push((place, Group { id, name, rows: rows.into_iter().map(|(_, row)| row).collect() }));
    }
    sorted.sort_by(|a, b| (&a.0, &a.1.id).cmp(&(&b.0, &b.1.id)));
    sidebar.projects = sorted.into_iter().map(|(_, group)| group).collect();
    sidebar
}

fn bots(store: &Store, waiting: &HashSet<&Target>) -> Vec<Row> {
    let mut rows = vec![];
    for held in store.bots.iter() {
        let target = Target::Bot(held.bot.id.clone());
        let new = store.seen.as_ref().is_some_and(|seen| seen.bot_is_new(&held.bot.id, held.news.at));
        let mark = mark(waiting.contains(&target), new && held.failed, held.working, new);
        let row = Row { target, name: bot_name(&held.bot.name), mark, pinned: held.bot.config.pinned };
        let place = (mark != Mark::NeedsYou, !row.pinned, Reverse(held.activity()), row.name.to_lowercase());
        rows.push(((place, held.bot.id.clone()), row));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows.into_iter().map(|(_, row)| row).collect()
}

fn task_row(store: &Store, task: &Task, waiting: &HashSet<&Target>) -> Row {
    let target = Target::Task(task.session.id.clone());
    let new = task.ended()
        && store.seen.as_ref().is_some_and(|seen| {
            seen.task_is_new(&task.session.id, task.session.started_at.unix_ms(), &task.step())
        });
    let failed = new && task.session.status == Status::Failed;
    let mark = mark(waiting.contains(&target), failed, task.working(), new);
    Row { target, name: task.name(), mark, pinned: task.session.pinned }
}

fn mark(needs_you: bool, failed: bool, working: bool, new: bool) -> Mark {
    let marks =
        [(needs_you, Mark::NeedsYou), (failed, Mark::Failed), (working, Mark::Working), (new, Mark::New)];
    marks.into_iter().find(|(holds, _)| *holds).map_or(Mark::None, |(_, mark)| mark)
}

pub(crate) fn bot_name(name: &str) -> String {
    first_text(&[name], "Bot")
}

pub(crate) fn project_name(project: &Project) -> String {
    let name = one_line(&project.name);
    if name.is_empty() { folder_name(&project.path) } else { name }
}

fn folder_name(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).map(one_line).find(|name| !name.is_empty());
    name.unwrap_or_else(|| "Other".into())
}

/// Finds the project of a task.
struct Projects<'a> {
    by_id: HashMap<&'a str, &'a Project>,
    by_folder: HashMap<String, &'a Project>,
}

impl<'a> Projects<'a> {
    fn new(projects: &'a [Project]) -> Self {
        Self {
            by_id: projects.iter().map(|project| (project.id.as_str(), project)).collect(),
            by_folder: projects.iter().map(|p| (folder(&p.machine_id, &p.path), p)).collect(),
        }
    }

    /// The id and name of the group.
    fn of(&self, session: &Session) -> (String, String) {
        let path = if session.project.is_empty() { &session.dir } else { &session.project };
        let folder = folder(&session.machine, path);
        // Tasks from before projects had ids know only their folder.
        let project = self.by_id.get(session.project_id.as_str()).or_else(|| self.by_folder.get(&folder));
        project.map_or_else(|| (folder, folder_name(path)), |p| (p.id.clone(), project_name(p)))
    }
}

/// The same for every way to write one folder.
fn folder(machine: &str, path: &str) -> String {
    let machine = if machine.is_empty() { "local" } else { machine };
    let windows = path.contains('\\') || path.as_bytes().get(1) == Some(&b':');
    let path = path.trim().split(['/', '\\']).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("/");
    format!("{machine}:{}", if windows { path.to_lowercase() } else { path })
}

/// Keeps the order of the sidebar while the pointer is over it.
#[derive(Default)]
pub struct HeldOrder {
    held: bool,
    bots: Vec<Target>,
    projects: Vec<(String, Vec<Target>)>,
}

impl HeldOrder {
    /// Call with `true` when the pointer enters the list and `false` when it leaves.
    pub fn hold(&mut self, held: bool) {
        self.held = held;
    }

    /// Whether this row stays, also when nothing but the order is a reason to show it.
    pub fn keeps(&self, target: &Target) -> bool {
        let mut rows = self.projects.iter().flat_map(|(_, rows)| rows).chain(&self.bots);
        self.held && rows.any(|held| held == target)
    }

    /// The sidebar to draw. While held, rows keep their place and new ones go last.
    pub fn arrange(&mut self, mut sidebar: Sidebar) -> Sidebar {
        if self.held {
            keep(&mut sidebar.bots, &self.bots, |row| &row.target);
            let groups: Vec<_> = self.projects.iter().map(|(id, _)| id.clone()).collect();
            keep(&mut sidebar.projects, &groups, |group| &group.id);
            for group in &mut sidebar.projects {
                if let Some((_, rows)) = self.projects.iter().find(|(id, _)| *id == group.id) {
                    keep(&mut group.rows, rows, |row| &row.target);
                }
            }
        }
        let targets = |rows: &[Row]| rows.iter().map(|row| row.target.clone()).collect::<Vec<_>>();
        self.bots = targets(&sidebar.bots);
        self.projects =
            sidebar.projects.iter().map(|group| (group.id.clone(), targets(&group.rows))).collect();
        sidebar
    }
}

fn keep<T, K: PartialEq>(items: &mut [T], order: &[K], key: impl Fn(&T) -> &K) {
    items.sort_by_cached_key(|item| order.iter().position(|held| held == key(item)).unwrap_or(order.len()));
}
