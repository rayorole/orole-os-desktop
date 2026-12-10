//! Home: the companion in its pool, and one message box that starts everything.

mod choices;
mod glass;
mod models;
mod pick;
mod pool;
mod scene;
mod send;
mod sign_in;

use std::{cell::Cell, rc::Rc};

use companion_state::Changes;
use gpui_kit::{
    AnyElement, App as Cx, AppContext, Context, Div, Entity, Focusable, Hsla, InteractiveElement,
    IntoElement, ParentElement, Pixels, Render, Role, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Task, Window, base::TestSupportExt, canvas, div, prelude::FluentBuilder, px,
};

use crate::{
    app::{Accounts, App, AppEvent, HomeScene, Route, Start},
    ui::{Draft, DraftEvent, Logo, Mark, MessageBox, State, theme},
};
use models::Model;
use pick::Pick;
use scene::{Glass, Scene};
use send::Sent;

/// The line with the controls of the message box.
const BUTTONS: Pixels = px(50.);

pub struct Home {
    app: Entity<App>,
    draft: Entity<Draft>,
    scene: Entity<Scene>,
    glass: Rc<Cell<Glass>>,
    /// For what is sent next. `None` when there is nothing to choose from.
    bot: Option<Pick>,
    project: Option<Pick>,
    /// Chosen for that only. `None` is the default.
    model: Option<Model>,
    full_access: Option<bool>,
    /// It is the page on screen.
    here: bool,
    /// The change comes from the choice in the box, so the keys stay there.
    choosing: bool,
    sending: bool,
    /// A folder is being added: until it is there, the project on screen is not the one meant.
    adding: bool,
    /// While sending: whether that takes so long that it is said, and the wait for it.
    slow: Option<(bool, Task<()>)>,
    /// What may have arrived. Sent again, it keeps its key.
    unsure: Option<Sent>,
    problem: Option<SharedString>,
    /// No account is signed in, so the box makes room for the choice of one.
    signed_out: bool,
    /// The account that is being signed in to. Without the task, the service stops waiting for it.
    signing_in: Option<(String, Task<()>)>,
    _follow: [Subscription; 3],
}

impl Home {
    pub fn new(app: Entity<App>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let draft = cx.new(|cx| Draft::new("What do you need?", window, cx));
        let scene = cx.new(|cx| Scene::new(window, cx));
        let follow = [
            cx.subscribe_in(&app, window, Self::follow),
            cx.subscribe_in(&draft, window, |this, draft, event, window, cx| match event {
                DraftEvent::Changed => {
                    let letters = draft.read(cx).text(cx).chars().count();
                    this.scene.update(cx, |scene, cx| scene.typed(letters, cx));
                    if this.problem.take().is_some() {
                        cx.notify();
                    }
                }
                DraftEvent::Send(text) => this.send(text.trim(), window, cx),
                DraftEvent::Stop => {}
            }),
            cx.observe(&draft, |_, _, cx| cx.notify()),
        ];
        let here = *app.read(cx).route() == Route::Home;
        let mut this = Self {
            glass: scene.read(cx).glass(),
            app,
            draft,
            scene,
            bot: None,
            project: None,
            model: None,
            full_access: None,
            here,
            choosing: false,
            sending: false,
            adding: false,
            slow: None,
            unsure: None,
            problem: None,
            signed_out: false,
            signing_in: None,
            _follow: follow,
        };
        if here {
            this.draft.focus_handle(cx).focus(window, cx);
        }
        this.refresh(cx);
        this.app.update(cx, App::check_accounts);
        this
    }

    fn follow(&mut self, _: &Entity<App>, event: &AppEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            AppEvent::Route => {
                let was_here = std::mem::replace(&mut self.here, *self.app.read(cx).route() == Route::Home);
                let choosing = std::mem::take(&mut self.choosing);
                if !self.here {
                    return;
                }
                if !was_here {
                    self.scene.update(cx, Scene::settle);
                    self.app.update(cx, App::check_accounts);
                }
                if !choosing {
                    self.draft.focus_handle(cx).focus(window, cx);
                }
            }
            AppEvent::Data(changes)
                if !changes.intersects(Changes::BOTS | Changes::PROJECTS | Changes::SETTINGS) =>
            {
                return;
            }
            AppEvent::Accounts => {
                let signed_out = matches!(self.app.read(cx).accounts(), Accounts::Missing(_));
                if std::mem::replace(&mut self.signed_out, signed_out) && !signed_out {
                    // Whatever went wrong before does not matter any more.
                    self.problem = None;
                    if self.here {
                        self.draft.focus_handle(cx).focus(window, cx);
                    }
                }
            }
            AppEvent::Link => return,
            AppEvent::Data(_) | AppEvent::Ui => {}
        }
        self.refresh(cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let app = self.app.read(cx);
        let still = app.ui().home_scene != HomeScene::Alive;
        self.scene.update(cx, |scene, cx| scene.set_still(still, cx));
        self.settle(cx);
        if self.here && self.app.read(cx).start() == Start::Task {
            // Only a code task needs them, and asking takes a while.
            self.app.update(cx, |app, cx| {
                if app.agents().is_none() {
                    drop(app.ask_agents(cx));
                }
            });
        }
        cx.notify();
    }

    /// Lays `inside` over the scene as glass.
    fn framed(&self, inside: impl IntoElement, buttons: Option<Pixels>, cx: &Context<Self>) -> Div {
        let (glass, scene, radius) = (self.glass.clone(), self.scene.entity_id(), theme(cx).radius_box);
        let place = canvas(
            move |bounds, _, cx| {
                let buttons = buttons.unwrap_or(bounds.size.height);
                let now = Glass { bounds, radius, buttons };
                if glass.replace(now) != now {
                    cx.notify(scene);
                }
            },
            move |bounds, _, window, cx| glass::shadow(bounds, radius, window, cx),
        );
        // What lies under it is not pressed too.
        div().relative().occlude().child(place.absolute().inset_0()).child(inside)
    }

    fn message_box(&self, cx: &Context<Self>) -> Div {
        let task = self.app.read(cx).start() == Start::Task;
        let model = task.then(|| self.model_menu(cx));
        let said = match (&self.problem, self.slow.as_ref().is_some_and(|(slow, _)| *slow)) {
            (Some(problem), _) => Some(problem_note(problem.clone(), cx)),
            (None, true) => Some(busy_note(if task { "Starting the code task" } else { "Sending" }, cx)),
            (None, false) if self.adding => Some(busy_note("Adding the folder", cx)),
            (None, false) if self.sending => None,
            (None, false) => self.gone(cx).map(|gone| problem_note(gone.into(), cx)),
        };
        let text = MessageBox::new(&self.draft).large().left(self.kind(cx));
        let text = if let Some(model) = model { text.right(model) } else { text };
        div().relative().child(self.framed(text, Some(BUTTONS), cx)).child(self.strip(cx)).children(said)
    }
}

impl Render for Home {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let app = self.app.read(cx);
        let off = app.ui().home_scene == HomeScene::Off;
        let inside = match app.accounts() {
            Accounts::Missing(accounts) => self.sign_in_card(accounts, cx),
            Accounts::Unknown | Accounts::Ready(_) => self.message_box(cx),
        };
        let heading = div()
            .id("title")
            .test_support()
            .role(Role::Heading)
            .aria_label("New, page")
            .absolute()
            .size(px(1.));
        let logo = off.then(|| div().flex().justify_center().mb(px(22.)).child(Logo(px(44.))));
        let column = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .pt(px(if off { 40. } else { 150. }))
            .px(px(24.))
            .pb(px(60.))
            .child(heading)
            .child(div().w_full().max_w(px(640.)).mx_auto().children(logo).child(inside));
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .when(!off, |home| home.child(div().absolute().inset_0().child(self.scene.clone())))
            .child(column)
    }
}

/// A line over the water, under what it is about. Nothing moves when it comes or goes.
fn note(role: Role, text: SharedString, color: Hsla, mark: Option<Mark>, cx: &Cx) -> AnyElement {
    let theme = theme(cx);
    div()
        .id("note")
        .test_support()
        .role(role)
        .aria_label(text.clone())
        .occlude()
        .flex()
        .items_center()
        .gap(px(8.))
        .absolute()
        .top_full()
        .left(px(8.))
        .right(px(8.))
        .mt(px(8.))
        .px(px(12.))
        .py(px(7.))
        .rounded(theme.radius)
        .bg(theme.background)
        .border_1()
        .border_color(theme.border)
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(color)
        .children(mark)
        .child(div().min_w_0().child(text))
        .into_any_element()
}

fn problem_note(text: SharedString, cx: &Cx) -> AnyElement {
    note(Role::Alert, text, theme(cx).destructive, None, cx)
}

fn busy_note(text: &'static str, cx: &Cx) -> AnyElement {
    note(Role::Status, text.into(), theme(cx).muted, Some(Mark::new("busy", State::Running)), cx)
}
