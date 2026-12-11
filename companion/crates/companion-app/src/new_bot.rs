//! New bot: its name and what it does. Everything else comes later, in the settings of the bot.

use gpui_kit::{
    App as Cx, AppContext, Context, Div, Entity, Focusable, InteractiveElement, IntoElement, ParentElement,
    Render, Role, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
    base::TestSupportExt,
    component::input::{InputEvent, InputState, TextareaState},
    div, px,
};

use crate::{
    app::{App, AppEvent, Route},
    pages::page,
    ui::{Button, Field, Toast, theme},
};

/// The most the service takes.
const LONGEST: usize = 80;

pub struct NewBot {
    app: Entity<App>,
    name: Entity<InputState>,
    work: Entity<TextareaState>,
    /// Of the name, once somebody tried to go on with it.
    wrong: Option<&'static str>,
    saving: bool,
    problem: Option<SharedString>,
    /// It is the page on screen.
    here: bool,
    _follow: [Subscription; 3],
}

impl NewBot {
    pub fn new(app: Entity<App>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Planner"));
        let work = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 12)
                .placeholder("Plan my week every Sunday and remind me of deadlines")
        });
        let follow = [
            cx.subscribe_in(&app, window, |this, app, event, window, cx| {
                if *event != AppEvent::Route {
                    return;
                }
                let was_here = std::mem::replace(&mut this.here, *app.read(cx).route() == Route::NewBot);
                if this.here {
                    this.name.focus_handle(cx).focus(window, cx);
                } else if was_here {
                    this.problem = None;
                }
            }),
            cx.subscribe_in(&name, window, |this, _, event, window, cx| match event {
                InputEvent::Change => {
                    (this.wrong, this.problem) = (None, None);
                    cx.notify();
                }
                InputEvent::PressEnter { secondary: true, .. } => this.create(window, cx),
                InputEvent::PressEnter { .. } => this.work.focus_handle(cx).focus(window, cx),
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
            }),
            cx.subscribe_in(&work, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { secondary: true, .. } => this.create(window, cx),
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
                InputEvent::PressEnter { .. } => {}
            }),
        ];
        let here = *app.read(cx).route() == Route::NewBot;
        Self { app, name, work, wrong: None, saving: false, problem: None, here, _follow: follow }
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let name = self.name.read(cx).value().trim().to_owned();
        self.wrong = match name.chars().count() {
            0 => Some("Give your bot a name."),
            long if long > LONGEST => Some("Use at most 80 characters."),
            _ => None,
        };
        self.problem = None;
        cx.notify();
        if self.wrong.is_some() {
            return self.name.focus_handle(cx).focus(window, cx);
        }
        self.saving = true;
        let work = self.work.read(cx).value().trim().to_owned();
        let made = self.app.update(cx, |app, cx| app.create_bot(name, work, cx));
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                cx.notify();
                match made {
                    Ok(id) => this.open(id, window, cx),
                    Err(problem) => this.failed(problem, cx),
                }
            });
        })
        .detach();
    }

    /// Everything that was typed stays.
    fn failed(&mut self, problem: String, cx: &mut Context<Self>) {
        if !self.here {
            let app = self.app.clone();
            let open = move |_: &mut Window, cx: &mut Cx| app.update(cx, |app, cx| app.go(Route::NewBot, cx));
            Toast::problem(problem.clone()).action("Open", open).show(cx);
        }
        self.problem = Some(problem.into());
    }

    fn open(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |name, cx| name.set_value("", window, cx));
        self.work.update(cx, |work, cx| work.set_value("", window, cx));
        self.app.update(cx, |app, cx| {
            // The owner may have opened something else meanwhile.
            if *app.route() == Route::NewBot {
                app.go(Route::Bot(id), cx);
            }
        });
    }
}

impl Render for NewBot {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let part = |field: Field| -> Div { div().py(px(13.)).child(field) };
        let name = Field::new("Name", &self.name).problem(self.wrong.map(Into::into)).disabled(self.saving);
        let work = Field::area("What should it do?", &self.work)
            .detail("Say it like you would to a person. You can change it later.")
            .disabled(self.saving);
        let theme = theme(cx);
        let problem = self.problem.clone().map(|problem| {
            div()
                .id("problem")
                .test_support()
                .role(Role::Alert)
                .aria_label(problem.clone())
                .mt(px(10.))
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(theme.destructive)
                .child(problem)
        });
        let create = Button::main("create", if self.saving { "Creating" } else { "Create bot" })
            .disabled(self.saving)
            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx)));
        let inside = div()
            .child(part(name).border_b_1().border_color(theme.border))
            .child(part(work).border_b_1().border_color(theme.border))
            .child(div().flex().mt(px(16.)).child(create))
            .children(problem);
        page("New bot", inside)
    }
}
