//! What is chosen for the next message or code task: which bot, or which project, model and access.

use std::cmp::Reverse;

use companion_protocol::{agents::PermissionMode, projects::Project, settings::AgentSettings};
use companion_state::{Changes, Target};
use gpui_kit::{
    AnyElement, App as Cx, Context, Div, Entity, Focusable, InteractiveElement, IntoElement, ParentElement,
    PathPromptOptions, Styled, Window, div, px,
};
use serde::Deserialize;

use super::{
    Home,
    models::{self, Model},
};
use crate::{
    app::{Accounts, App, Route, Start, now_ms},
    ui::{BotShape, Button, Choice, Dialog, Icon, Menu, MenuItem, icon, theme},
};

const WAIT: &str = "Wait until this is sent.";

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
    /// The chosen one, the last one, or the first.
    pub(super) fn chosen_bot(&self, cx: &Cx) -> Option<(String, String)> {
        let app = self.app.read(cx);
        let mut bots = bots(app);
        let find = |id: &str| bots.iter().position(|(each, _)| each == id);
        let chosen = self.bot.as_deref().and_then(find).or_else(|| find(&app.ui().last_bot)).unwrap_or(0);
        (chosen < bots.len()).then(|| bots.swap_remove(chosen))
    }

    /// The chosen one, the last one, or the one used last in Orole OS. Its folder is there.
    pub(super) fn chosen_project<'a>(&self, cx: &'a Cx) -> Option<&'a Project> {
        let app = self.app.read(cx);
        let there: Vec<_> = projects(app).into_iter().filter(|project| !project.missing).collect();
        let find = |id: &str| there.iter().find(|project| project.id == id);
        let chosen = self.project.as_deref().and_then(find).or_else(|| find(&app.ui().last_project));
        chosen.or(there.first()).copied()
    }

    /// `None` while the service looks for them, and when there is none.
    pub(super) fn chosen_model(&self, cx: &Cx) -> Option<Model> {
        let app = self.app.read(cx);
        let agents = app.agents()?.as_ref().ok()?;
        let signed_in: &[String] = match app.accounts() {
            Accounts::Ready(ids) => ids,
            _ => &[],
        };
        let chosen = self.model.clone().filter(|model| models::all(agents).contains(model));
        chosen.or_else(|| models::first(agents, signed_in))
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
            Start::Bot if app.loaded(Changes::BOTS) => vec![self.bot_menu(cx)],
            Start::Task if app.loaded(Changes::PROJECTS) => {
                vec![self.project_menu(cx), self.access_menu(cx)]
            }
            _ => vec![],
        };
        let back = theme(cx).background.opacity(0.78);
        let pill = |chip| div().occlude().min_w_0().rounded(px(13.)).bg(back).child(chip);
        div().flex().gap(px(2.)).min_h(px(33.)).pt(px(7.)).px(px(8.)).children(chips.into_iter().map(pill))
    }

    fn bot_menu(&self, cx: &Context<Self>) -> AnyElement {
        let Some((id, name)) = self.chosen_bot(cx) else {
            let app = self.app.clone();
            return Button::chip("new-bot", "Make your first bot")
                .small()
                .with_icon(Icon::Plus)
                .on_click(move |_, _, cx| app.update(cx, |app, cx| app.go(Route::NewBot, cx)))
                .into_any_element();
        };
        let shape = |app: &App, id: &str, size| app.store().bot(id).map(|bot| BotShape::new(bot, px(size)));
        let button = chip("bot", "Bot", name).small().disabled(self.sending);
        let button = match shape(self.app.read(cx), &id, 12.) {
            Some(shape) => button.lead(shape),
            None => button,
        };
        let (app, home) = (self.app.clone(), cx.entity());
        Menu::new("bots", button, move |_, cx| {
            let app = app.read(cx);
            let item = |(bot, name): (String, String)| {
                let checked = bot == id;
                let lead = shape(app, &bot, 14.);
                let about = app.store().bot(&bot).map(|bot| bot.description.trim().to_owned());
                let item = MenuItem::new(name, change(&home, move |home, _, _| home.bot = Some(bot.clone())));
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
        let Some(project) = self.chosen_project(cx) else {
            return Button::chip("add-folder", "Add a folder")
                .small()
                .with_icon(Icon::Plus)
                .disabled(self.sending)
                .on_click(move |_, window, cx| change(&home, Self::pick_folder)(window, cx))
                .into_any_element();
        };
        let (app, id) = (self.app.clone(), project.id.clone());
        let button = chip("project", "Project", project_name(project))
            .small()
            .with_icon(Icon::Folder)
            .disabled(self.sending);
        Menu::new("projects", button, move |_, cx| {
            let quiet = theme(cx).muted;
            let projects = projects(app.read(cx));
            let same = |name: &str| projects.iter().filter(|each| project_name(each) == name).count() > 1;
            let item = |project: &&Project| {
                let (name, of) = (project_name(project), project.id.clone());
                let twice = same(&name);
                let item =
                    MenuItem::new(name, change(&home, move |home, _, _| home.project = Some(of.clone())))
                        .lead(icon(Icon::Folder).text_color(quiet))
                        .checked(project.id == id);
                let item = if twice { item.detail(project.path.clone()) } else { item };
                if project.missing { item.disabled("This folder is not there any more.") } else { item }
            };
            let add = MenuItem::new("Add a folder", change(&home, Self::pick_folder))
                .lead(icon(Icon::Plus).text_color(quiet))
                .checked(false);
            projects.iter().map(item).chain([add]).collect()
        })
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
                    let Ok(added) =
                        this.update(cx, |this, cx| this.app.update(cx, |app, cx| app.add_folder(folder, cx)))
                    else {
                        return;
                    };
                    added.await
                }
                Ok(Err(_)) => Err("Windows could not show your folders. Try again.".into()),
                _ => return,
            };
            let _ = this.update(cx, |this, cx| {
                match added {
                    Ok(project) => this.project = Some(project),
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
                .detail("Asks before risky steps.")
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
        let Some(chosen) = chosen else {
            let why = match app.agents() {
                None => "Looking for models",
                Some(Ok(_)) => "No AI for code tasks is installed on this PC.",
                Some(Err(_)) => "The models could not be read. Send tries again.",
            };
            return Button::chip("model", "Model").disabled(true).hint(why).into_any_element();
        };
        let (app, home) = (self.app.clone(), cx.entity());
        let button = chip("model", "Model", chosen.label()).disabled(self.sending);
        Menu::new("models", button, move |_, cx| {
            let agents = app.read(cx).agents().and_then(|agents| agents.clone().ok());
            let item = |model: Model| {
                let (name, agent, checked) = (model.name.clone(), model.agent_name.clone(), model == chosen);
                let choose = change(&home, move |home, _, _| home.model = Some(model.clone()));
                let item = MenuItem::new(name.clone(), choose).checked(checked);
                if name == agent { item } else { item.detail(agent) }
            };
            agents.iter().flat_map(|agents| models::all(agents)).map(item).collect()
        })
        .into_any_element()
    }
}

fn ask_full_access(home: &Entity<Home>, window: &mut Window, cx: &mut Cx) {
    let text = "It can then run any command without asking. Commands can reach everything you can, also your files and saved passwords.";
    let yes = change(home, |home, _, _| home.full_access = Some(true));
    Dialog::new("Give this code task full access?", text, "Give full access", yes).risk().open(window, cx);
}
