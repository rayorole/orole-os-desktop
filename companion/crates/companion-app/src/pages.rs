//! The main part of the window: the page of the route.

use companion_state::{Changes, Target};
use gpui_kit::{
    AnyElement, App as Cx, AppContext, Context, Div, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, RenderOnce, Role, StatefulInteractiveElement, Styled, Subscription, Window,
    base::TestSupportExt, div, px,
};

use crate::{
    app::{App, AppEvent, Page, Route},
    home::Home,
    new_bot::NewBot,
    title_bar::HEIGHT,
    ui::{BotShape, Head, theme},
};

pub struct Pages {
    app: Entity<App>,
    /// Both stay, so that what was typed is there again.
    home: Entity<Home>,
    new_bot: Entity<NewBot>,
    _follow: Subscription,
}

impl Pages {
    pub fn new(app: Entity<App>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lists = Changes::BOTS | Changes::TASKS | Changes::PROJECTS;
        let follow = cx.subscribe(&app, move |this, _, event, cx| {
            let named = this.app.read(cx).target().is_some();
            match event {
                AppEvent::Route => cx.notify(),
                AppEvent::Ui if named => cx.notify(),
                AppEvent::Data(changes) if named && changes.intersects(lists) => cx.notify(),
                _ => {}
            }
        });
        let home = cx.new(|cx| Home::new(app.clone(), window, cx));
        let new_bot = cx.new(|cx| NewBot::new(app.clone(), window, cx));
        Self { app, home, new_bot, _follow: follow }
    }

    /// The name of a bot or a task above its page.
    fn of_target(&self, target: &Target, cx: &Cx) -> AnyElement {
        let app = self.app.read(cx);
        let (kind, not_yet, gone, list) = match target {
            Target::Bot(_) => (
                "bot",
                "You can’t chat with this bot here yet. Open Orole OS to do that.",
                "This bot is not there any more.",
                Changes::BOTS,
            ),
            Target::Task(_) => (
                "code task",
                "You can’t follow this code task here yet. Open Orole OS to do that.",
                "This code task is not there any more.",
                Changes::TASKS,
            ),
        };
        let Some((name, project)) = app.name_of(target) else {
            let known = app.loaded(list);
            return div().pt(HEIGHT).children(known.then(|| feed(NotYet(gone)))).into_any_element();
        };
        let head = Head::new(name, kind).detail(project.map(Into::into)).aside(app.ui().sidebar_hidden);
        let head = match app.store().bot(target.id()) {
            Some(bot) => head.lead(BotShape::new(bot, px(14.))),
            None => head,
        };
        div().child(head).child(feed(NotYet(not_yet))).into_any_element()
    }
}

impl Render for Pages {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let app = self.app.read(cx);
        if let Some(target) = app.target() {
            return self.of_target(&target, cx);
        }
        let (title, text) = match app.route() {
            Route::NewBot => return self.new_bot.clone().into_any_element(),
            Route::Page(Page::Automations) => (
                "Automations",
                "Your automations keep running. You can’t see or change them here yet. Open Orole OS to do that.",
            ),
            Route::Page(Page::AppsAndSkills) => (
                "Apps and skills",
                "You can’t see or change your apps and skills here yet. Open Orole OS to do that.",
            ),
            Route::Page(Page::Settings(_)) => {
                ("Settings", "You can’t change settings here yet. Open Orole OS to do that.")
            }
            Route::Home | Route::Bot(_) | Route::Task(_) => return self.home.clone().into_any_element(),
        };
        page(title, NotYet(text))
    }
}

/// As wide as a conversation.
fn feed(inside: impl IntoElement) -> Div {
    div().px(px(24.)).pt(px(20.)).child(div().max_w(px(720.)).mx_auto().child(inside))
}

/// For everything that a later phase builds: it says so, and where to go meanwhile.
#[derive(IntoElement)]
struct NotYet(&'static str);

impl RenderOnce for NotYet {
    fn render(self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        div()
            .id("not-yet")
            .test_support()
            .role(Role::Label)
            .aria_label(self.0)
            .text_color(theme(cx).muted)
            .child(self.0)
    }
}

/// A page with its name above it. It scrolls when it does not fit.
pub fn page(title: &'static str, inside: impl IntoElement) -> AnyElement {
    let head = div()
        .id("title")
        .test_support()
        .role(Role::Heading)
        .aria_label(format!("{title}, page"))
        .mt(px(8.))
        .mb(px(14.))
        .text_size(px(24.))
        .line_height(px(36.))
        .font_weight(FontWeight::MEDIUM)
        .child(title);
    div()
        .id("page")
        .size_full()
        .overflow_y_scroll()
        .pt(px(34.))
        .px(px(24.))
        .pb(px(40.))
        .child(div().max_w(px(660.)).mx_auto().child(head).child(inside))
        .into_any_element()
}
