//! What is chosen for the next message or code task: which bot, or which project, model and access.

use std::cmp::Reverse;

use companion_protocol::{agents::PermissionMode, projects::Project, settings::AgentSettings};
use companion_state::{Changes, Target};
use gpui_kit::{
    AnyElement, App as Cx, Context, Div, Entity, Focusable, InteractiveElement, IntoElement, ParentElement,
    PathPromptOptions, Styled, Window, div, prelude::FluentBuilder, px,
};
use serde::Deserialize;

use super::{
    Home,
    models::{self, Model},
    pick::Pick,
};
use crate::{
    app::{Accounts, App, Route, Start, now_ms},
    ui::{BotShape, Button, Choice, Dialog, Icon, Mark, Menu, MenuItem, State, icon, theme},
};

const WAIT: &str = "Wait until this is sent.";
pub(super) const NO_BOT: &str = "Make a bot first, or choose Code task.";
pub(super) const NO_PROJECT: &str = "Add the folder to work in first.";

/// What has to be there before one can be chosen.
pub(super) const BOTS: Changes = Changes::BOTS.union(Changes::SETTINGS);
pub(super) const PROJECTS: Changes = Changes::PROJECTS.union(Changes::SETTINGS);

/// The bots as the sidebar has them: their ids and names.
fn bots(app: &App) -> Vec<(String, String)> {
    let rows = app.store().sidebar(now_ms(), false).bots.into_iter();
    rows.filter_map(|row| match row.target {
        Target::Bot(id) => Some((id, row.name)),
        Target::Task(_) => None,
    })
    .collect()
}

/// Those on this PC, the last one used first.
fn projects(app: &App) -> Vec<&Project> {
    let local = |project: &&Project| matches!(project.machine_id.as_str(), "" | "local");
    let mut projects: Vec<_> = app.store().projects().iter().filter(local).collect();
    projects.sort_by_key(|project| Reverse(project.last_opened));
    projects
}

/// The ids and names of the projects that still have their folder.
fn folders(app: &App) -> Vec<(String, String)> {
    let there = projects(app).into_iter().filter(|project| !project.missing);
    there.map(|project| (project.id.clone(), project_name(project))).collect()
}

fn project_name(project: &Project) -> String {
    if project.name.trim().is_empty() { project.path.clone() } else { project.name.clone() }
}

fn agent_settings(app: &App) -> AgentSettings {
    let stored = app.store().setting("agents");
    stored.and_then(|stored| AgentSettings::deserialize(stored).ok()).unwrap_or_default()
}

/// Read out as "Bot: Planner".
fn chip(id: &'static str, what: &str, chosen: impl AsRef<str>) -> Button {
    let chosen = chosen.as_ref();
    Button::chip(id, chosen.to_owned()).spoken(format!("{what}: {chosen}"))
}

/// A change to the choices, from a menu. The owner can go on writing after it.
fn change(
    home: &Entity<Home>,
    change: impl Fn(&mut Home, &mut Window, &mut Context<Home>) + 'static,
) -> impl Fn(&mut Window, &mut Cx) + 'static {
    let home = home.clone();
    move |window, cx| {
        home.update(cx, |home, cx| {
            home.draft.focus_handle(cx).focus(window, cx);
            change(home, window, cx);
            home.problem = None;
            cx.notify();
        });
    }
}

impl Home {
    /// After the lists changed. What was used last is in the settings, so before those nothing is chosen.
    pub(super) fn settle(&mut self, cx: &Cx) {
        let app = self.app.read(cx);
        let written = !self.draft.read(cx).text(cx).trim().is_empty();
        if app.loaded(BOTS) {
            self.bot = Pick::follow(self.bot.take(), &bots(app), &app.ui().last_bot, written);
        }
        if app.loaded(PROJECTS) {
            let last = &app.ui().last_project;
            self.project = Pick::follow(self.project.take(), &folders(app), last, written);
        }
    }

    /// What the owner meant and cannot have any more, and what to do.
    pub(super) fn gone(&self, cx: &Cx) -> Option<String> {
        let app = self.app.read(cx);
        let (name, next) = match app.start() {
            Start::Bot => {
                let bot = self.bot.as_ref().filter(|bot| bot.gone)?;
                (bot.name.as_str(), if bots(app).is_empty() { NO_BOT } else { "Choose another bot." })
            }
            Start::Task => match self.project.as_ref().filter(|project| project.gone) {
                Some(project) if folders(app).is_empty() => (project.name.as_str(), NO_PROJECT),
                Some(project) => (project.name.as_str(), "Choose another project."),
                None => {
                    let others = !models::all(app.agents()?.as_ref().ok()?).is_empty();
                    let model = self.model.as_ref().filter(|_| others && self.chosen_model(cx).is_none())?;
                    (model.name.as_str(), "Choose another model.")
                }
            },
        };
        Some(format!("{name} is not there any more. {next}"))
    }

    /// `None` while the service looks for them, when there is none, and when the chosen one is gone.
    pub(super) fn chosen_model(&self, cx: &Cx) -> Option<Model> {
        let app = self.app.read(cx);
        let agents = app.agents()?.as_ref().ok()?;
        if let Some(chosen) = &self.model {
            let same = |model: &Model| (&model.agent, &model.id) == (&chosen.agent, &chosen.id);
            return models::all(agents).into_iter().find(same);
        }
        let signed_in: &[String] = match app.accounts() {
            Accounts::Ready(ids) => ids,
            _ => &[],
        };
        models::first(agents, signed_in)
    }

    /// Why the next code task cannot have full access.
    fn no_full_access(&self, cx: &Cx) -> Option<&'static str> {
        if agent_settings(self.app.read(cx)).yolo_disabled {
            return Some("Full access is turned off in your settings.");
        }
        let cannot = self.chosen_model(cx).is_some_and(|model| !model.full_access);
        cannot.then_some("This model always asks first.")
    }

    /// The settings say how it starts. What is chosen here is never written there.
    pub(super) fn has_full_access(&self, cx: &Cx) -> bool {
        let default = || agent_settings(self.app.read(cx)).default_permission_mode == PermissionMode::Yolo;
        self.no_full_access(cx).is_none() && self.full_access.unwrap_or_else(default)
    }

    /// Bot or code task.
    pub(super) fn kind(&self, cx: &Context<Self>) -> Choice {
        let chosen = usize::from(self.app.read(cx).start() == Start::Task);
        let home = cx.entity();
        let kind = Choice::new("kind", "What to start", ["Bot", "Code task"], chosen);
        if self.sending {
            return kind.disabled(WAIT);
        }
        kind.on_change(move |index, _, cx| {
            let start = if index == 0 { Start::Bot } else { Start::Task };
            home.update(cx, |home, cx| {
                (home.choosing, home.problem) = (true, None);
                home.app.update(cx, |app, cx| app.go_home(start, cx));
            });
        })
    }

    /// The line under the box.
    pub(super) fn strip(&self, cx: &Context<Self>) -> Div {
        let app = self.app.read(cx);
        let chips = match app.start() {
            Start::Bot if app.loaded(BOTS) => vec![self.bot_menu(cx)],
            Start::Task if app.loaded(PROJECTS) => {
                vec![self.project_menu(cx), self.access_menu(cx)]
            }
            _ => vec![],
        };
        let back = theme(cx).background.opacity(0.78);
        let pill = |chip| div().occlude().min_w_0().rounded(px(13.)).bg(back).child(chip);
        div().flex().gap(px(2.)).min_h(px(33.)).pt(px(7.)).px(px(8.)).children(chips.into_iter().map(pill))
    }

    fn bot_menu(&self, cx: &Context<Self>) -> AnyElement {
        let Some(chosen) = self.bot.clone().filter(|_| !bots(self.app.read(cx)).is_empty()) else {
            let app = self.app.clone();
            return Button::chip("new-bot", "Make your first bot")
                .small()
                .with_icon(Icon::Plus)
                .on_click(move |_, _, cx| app.update(cx, |app, cx| app.go(Route::NewBot, cx)))
                .into_any_element();
        };
        let shape = |app: &App, id: &str, size| app.store().bot(id).map(|bot| BotShape::new(bot, px(size)));
        let button = if chosen.gone {
            Button::chip("bot", "Choose a bot")
        } else {
            let button = chip("bot", "Bot", &chosen.name);
            match shape(self.app.read(cx), &chosen.id, 12.) {
                Some(shape) => button.lead(shape),
                None => button,
            }
        };
        let button = button.small().disabled(self.sending);
        let (app, home) = (self.app.clone(), cx.entity());
        Menu::new("bots", button, move |_, cx| {
            let app = app.read(cx);
            let item = |(bot, name): (String, String)| {
                let checked = bot == chosen.id;
                let lead = shape(app, &bot, 14.);
                let about = app.store().bot(&bot).map(|bot| bot.description.trim().to_owned());
                let pick = Pick::by_owner(bot, name.clone());
                let item =
                    MenuItem::new(name, change(&home, move |home, _, _| home.bot = Some(pick.clone())));
                let item = item.checked(checked);
                let item = if let Some(lead) = lead { item.lead(lead) } else { item };
                match about.as_deref().and_then(|about| about.lines().next()) {
                    Some(about) => item.detail(about.to_owned()),
                    None => item,
                }
            };
            bots(app).into_iter().map(item).collect()
        })
        .into_any_element()
    }

    fn project_menu(&self, cx: &Context<Self>) -> AnyElement {
        let home = cx.entity();
        let Some(chosen) = self.project.clone().filter(|_| !folders(self.app.read(cx)).is_empty()) else {
            return Button::chip("add-folder", "Add a folder")
                .small()
                .with_icon(Icon::Plus)
                .disabled(self.sending || self.adding)
                .on_click(move |_, window, cx| change(&home, Self::pick_folder)(window, cx))
                .into_any_element();
        };
        let app = self.app.clone();
        let button = if chosen.gone {
            Button::chip("project", "Choose a project")
        } else {
            chip("project", "Project", &chosen.name)
        };
        let button = button.small().with_icon(Icon::Folder).disabled(self.sending || self.adding);
        Menu::new("projects", button, move |_, cx| {
            let color = theme(cx).foreground;
            let projects = projects(app.read(cx));
            let same = |name: &str| projects.iter().filter(|each| project_name(each) == name).count() > 1;
            let item = |project: &&Project| {
                let name = project_name(project);
                let (twice, pick) = (same(&name), Pick::by_owner(project.id.clone(), name.clone()));
                let item =
                    MenuItem::new(name, change(&home, move |home, _, _| home.project = Some(pick.clone())))
                        .lead(icon(Icon::Folder).text_color(color))
                        .checked(project.id == chosen.id);
                let item = if twice { item.detail(project.path.clone()) } else { item };
                if project.missing { item.disabled("This folder is not there any more.") } else { item }
            };
            let add = MenuItem::new("Add a folder", change(&home, Self::pick_folder))
                .lead(icon(Icon::Plus).text_color(color))
                .checked(false)
                .fixed();
            projects.iter().map(item).chain([add]).collect()
        })
        .width(px(230.))
        .into_any_element()
    }

    /// Asks Windows for a folder and makes it the project of the next code task.
    fn pick_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add a folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let added = match asked.await {
                Ok(Ok(Some(paths))) => {
                    let Some(folder) = paths.into_iter().next() else { return };
                    let Ok(added) = this.update(cx, |this, cx| {
                        this.set_adding(true, cx);
                        this.app.update(cx, |app, cx| app.add_folder(folder, cx))
                    }) else {
                        return;
                    };
                    added.await
                }
                Ok(Err(_)) => Err("Windows could not show your folders. Try again.".into()),
                _ => return,
            };
            let _ = this.update(cx, |this, cx| {
                this.set_adding(false, cx);
                match added {
                    Ok(project) => {
                        this.project = Some(Pick::by_owner(project.id.clone(), project_name(&project)));
                    }
                    Err(problem) => this.problem = Some(problem.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn access_menu(&self, cx: &Context<Self>) -> AnyElement {
        let (full, refused, home) = (self.has_full_access(cx), self.no_full_access(cx), cx.entity());
        let button = chip("access", "Access", if full { "Full access" } else { "Ask first" });
        let button = button.small().with_icon(Icon::Shield).disabled(self.sending);
        Menu::new("accesses", button, move |_, _| {
            let ask = MenuItem::new("Ask first", change(&home, |home, _, _| home.full_access = Some(false)))
                .detail("Reads freely, asks before changing anything.")
                .checked(!full);
            let free = change(&home, move |_, window, cx| {
                if !full {
                    ask_full_access(&cx.entity(), window, cx);
                }
            });
            let free =
                MenuItem::new("Full access", free).detail("Does everything without asking.").checked(full);
            vec![ask, if let Some(why) = refused { free.disabled(why) } else { free }]
        })
        .into_any_element()
    }

    pub(super) fn model_menu(&self, cx: &Context<Self>) -> AnyElement {
        let chosen = self.chosen_model(cx);
        let app = self.app.read(cx);
        let others = app.agents().and_then(|agents| agents.as_ref().ok()).map(|agents| models::all(agents));
        if chosen.is_none() && others.is_none_or(|others| others.is_empty()) {
            let why = match app.agents() {
                None => "Looking for models",
                Some(Ok(_)) => "No AI for code tasks is installed on this PC.",
                Some(Err(_)) => "The models could not be read. Send tries again.",
            };
            let button = Button::chip("model", "Model").disabled(true).hint(why);
            let looking = app.agents().is_none();
            return button
                .when(looking, |button| button.lead(Mark::new("looking", State::Running).small()))
                .into_any_element();
        }
        let (app, home, glass) = (self.app.clone(), cx.entity(), self.glass.clone());
        let button = match &chosen {
            Some(model) => chip("model", "Model", &model.name),
            None => Button::chip("model", "Choose a model"),
        };
        let button = button.disabled(self.sending);
        Menu::new("models", button, move |_, cx| {
            let agents = app.read(cx).agents().and_then(|agents| agents.clone().ok());
            let item = |model: Model| {
                let (name, agent, checked) =
                    (model.name.clone(), model.agent_name.clone(), Some(&model) == chosen.as_ref());
                let choose = change(&home, move |home, _, _| home.model = Some(model.clone()));
                MenuItem::new(name, choose).group(agent).checked(checked)
            };
            agents.iter().flat_map(|agents| models::all(agents)).map(item).collect()
        })
        .width(px(320.))
        .above(move || glass.get().bounds)
        .into_any_element()
    }
}

fn ask_full_access(home: &Entity<Home>, window: &mut Window, cx: &mut Cx) {
    let text = "It can then run any command without asking. Commands can reach everything you can, also your files and saved passwords.";
    let yes = change(home, |home, _, _| home.full_access = Some(true));
    Dialog::new("Give this code task full access?", text, "Give full access", yes).risk().open(window, cx);
}
