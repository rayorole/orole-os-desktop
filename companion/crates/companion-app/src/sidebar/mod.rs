//! The bots and the code tasks, each in their own section, and the way to everything else.

mod edge;
mod keys;
mod lines;
mod list;
mod menu;
mod rename;

use std::time::Duration;

use companion_state::{Changes, HeldOrder, Tab, Target};
use gpui_kit::{
    AppContext, Context, Div, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Render, ScrollHandle, Styled, Subscription, Task, Window, div, prelude::FluentBuilder, px,
};

use crate::{
    app::{App, AppEvent, Page, Route, Start, now_ms},
    title_bar::{Brand, DragStrip},
    ui::{Glide, Icon, Popup, ROW_HEIGHT, Row, icon, motion, theme},
};
use edge::Drag;
use lines::{Lines, Spot};
use rename::Rename;

/// Until it has slid out of view.
const LEAVE: Duration = Duration::from_millis(350);

pub struct Sidebar {
    app: Entity<App>,
    lines: Lines,
    order: HeldOrder,
    /// The older tasks are shown too.
    older: bool,
    scroll: ScrollHandle,
    /// Of the whole list: it takes the keys for its rows.
    focus: FocusHandle,
    /// Where the arrow keys are.
    at: Option<Spot>,
    /// The pointer is over the list.
    over: bool,
    /// The pointer is over this row.
    over_row: Option<Target>,
    menu: Entity<Popup>,
    menu_of: Option<Target>,
    rename: Option<Rename>,
    /// Counts the times the selected row got another place. Its fill glides from row to row, not with a row.
    moved: usize,
    /// Its edge is being dragged.
    drag: Option<Drag>,
    hidden: bool,
    /// It slides out of view.
    leaving: Option<Task<()>>,
    _follow: [Subscription; 2],
}

impl Sidebar {
    pub fn new(app: Entity<App>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let from = focus.clone();
        let menu = cx.new(|cx| Popup::new(from, window, cx));
        let follow = [
            cx.subscribe_in(&app, window, |this, _, event, window, cx| match event {
                AppEvent::Data(_) => this.refresh(cx),
                AppEvent::Route => {
                    this.refresh(cx);
                    if let Some(target) = this.app.read(cx).target() {
                        this.reveal(&Spot::Row(target));
                    }
                    cx.notify();
                }
                AppEvent::Ui => this.follow_ui(window, cx),
                AppEvent::Link | AppEvent::Accounts => {}
            }),
            cx.observe(&menu, |this, menu, cx| {
                if !menu.read(cx).is_open() {
                    this.menu_of = None;
                }
                this.refresh(cx);
                cx.notify();
            }),
        ];
        let hidden = app.read(cx).ui().sidebar_hidden;
        let mut this = Self {
            app,
            lines: Lines::default(),
            order: HeldOrder::default(),
            older: false,
            scroll: ScrollHandle::new(),
            focus,
            at: None,
            over: false,
            over_row: None,
            menu,
            menu_of: None,
            rename: None,
            moved: 0,
            drag: None,
            hidden,
            leaving: None,
            _follow: follow,
        };
        this.refresh(cx);
        this
    }

    /// Takes over what the store has, and draws again only when something in the list changed.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.order.hold(self.over || self.menu_of.is_some() || self.rename.is_some());
        self.arrange(true, cx);
    }

    /// Opening an old task makes it seen. It keeps its row while it is open, and with `keep` while the order waits.
    fn arrange(&mut self, keep: bool, cx: &mut Context<Self>) {
        let app = self.app.read(cx);
        let open = app.target();
        let stays = |target: &Target| open.as_ref() == Some(target) || keep && self.order.keeps(target);
        let sidebar = app.store().sidebar_keeping(now_ms(), self.older, stays);
        let sidebar = self.order.arrange(sidebar);
        let lines = Lines::new(sidebar, (app.loaded(Changes::BOTS), app.loaded(Changes::TASKS)));
        if lines == self.lines {
            return;
        }
        let selected = open.map(Spot::Row);
        let top = |lines: &Lines| selected.as_ref().and_then(|spot| lines.top_of(spot));
        if top(&lines) != top(&self.lines) {
            self.moved += 1;
        }
        let before = std::mem::replace(&mut self.lines, lines);
        self.keep_place(&before);
        cx.notify();
    }

    fn follow_ui(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hidden = self.app.read(cx).ui().sidebar_hidden;
        if std::mem::replace(&mut self.hidden, hidden) != hidden {
            if hidden {
                Popup::close(&self.menu, window, cx);
                self.end_rename(window, cx);
                // The list that is gone does not tell it.
                (self.over, self.over_row) = (false, None);
                self.refresh(cx);
            }
            self.leaving = (hidden && !cx.reduce_motion()).then(|| {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(LEAVE).await;
                    let _ = this.update(cx, |this, cx| {
                        this.leaving = None;
                        cx.notify();
                    });
                })
            });
        }
        cx.notify();
    }

    /// New, and the pages that are not a bot or a task.
    fn nav(&self, cx: &mut Context<Self>) -> Div {
        let pages = [
            ("New", Icon::Edit, Route::Home),
            ("Automations", Icon::Clock, Route::Page(Page::Automations)),
            ("Apps and skills", Icon::Grid, Route::Page(Page::AppsAndSkills)),
        ];
        let route = self.app.read(cx).route();
        let on = pages.iter().position(|(_, _, page)| page == route);
        let rows = pages.map(|(name, shape, page)| self.page_row(name, shape, page, cx));
        let nav = div()
            .relative()
            .when_some(on, |nav, on| nav.child(Glide::new("glide", ROW_HEIGHT * on, ROW_HEIGHT)))
            .children(rows);
        div().flex_none().px(px(8.)).child(nav).on_key_down(step)
    }

    fn foot(&self, cx: &mut Context<Self>) -> Div {
        let on = matches!(self.app.read(cx).route(), Route::Page(Page::Settings(_)));
        let page = Route::Page(Page::Settings(Tab::General));
        let foot = div()
            .relative()
            .when(on, |foot| foot.child(Glide::new("settings-glide", px(0.), ROW_HEIGHT)))
            .child(self.page_row("Settings", Icon::Settings, page, cx));
        div().flex_none().px(px(8.)).pt(px(6.)).pb(px(8.)).child(foot).on_key_down(step)
    }

    fn page_row(&self, name: &'static str, shape: Icon, page: Route, cx: &mut Context<Self>) -> Row {
        let on = match (self.app.read(cx).route(), &page) {
            (Route::Page(Page::Settings(_)), Route::Page(Page::Settings(_))) => true,
            (now, page) => now == page,
        };
        let color = if on { theme(cx).foreground } else { theme(cx).muted };
        Row::new(name, name).lead(icon(shape).text_color(color)).selected(on).on_click(cx.listener(
            move |this, _, _, cx| {
                this.app.update(cx, |app, cx| match &page {
                    Route::Home => app.go_home(Start::Bot, cx),
                    page => app.go(page.clone(), cx),
                });
            },
        ))
    }
}

/// The arrow keys also go through the rows outside the list.
fn step(event: &KeyDownEvent, window: &mut Window, cx: &mut gpui_kit::App) {
    if event.keystroke.modifiers.modified() {
        return;
    }
    match event.keystroke.key.as_str() {
        "down" => window.focus_next(cx),
        "up" => window.focus_prev(cx),
        _ => return,
    }
    cx.stop_propagation();
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let there = !self.hidden || self.leaving.is_some();
        let width = self.width(cx);
        let theme = theme(cx);
        let inside = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .w(px(width))
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.sidebar);
        let inside = there.then(|| {
            inside
                .child(DragStrip)
                .child(Brand)
                .child(self.nav(cx))
                .child(self.list(window, cx))
                .child(self.foot(cx))
        });
        let room = div().relative().flex_none().h_full().overflow_hidden().children(inside);
        // Before the settings are read it is not known whether to show it: what comes then is no movement.
        let known = usize::from(self.app.read(cx).loaded(Changes::SETTINGS));
        let shown = if self.hidden { 0. } else { 1. };
        div()
            .relative()
            .flex_none()
            .h_full()
            .child(motion::spring(room, ("shown", known), shown, move |room, shown| {
                room.w(px(width * shown.clamp(0., 1.)))
            }))
            .when(!self.hidden, |sidebar| sidebar.child(self.edge(window, cx)))
            .children(self.draw_menu(window, cx))
    }
}
