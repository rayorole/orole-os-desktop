//! Search over the app: Ctrl+K or the button beside the name. Escape or a click beside it closes it.

mod lines;

use std::time::Duration;

use companion_client::LinkState;
use companion_protocol::chat::{Bot, MessageHit};
use companion_state::Command;
use companion_state::Tab;
use gpui_kit::{
    AnyElement, App as Cx, AppContext, Context, Entity, FocusHandle, Focusable, FontWeight, Global,
    InteractiveElement, IntoElement, ParentElement, Render, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, Window,
    base::{FocusTrapElement, TestSupportExt},
    component::input::{Escape, Input, InputEvent, InputState, MoveDown, MoveUp},
    div,
    prelude::FluentBuilder,
    px,
};

pub use lines::{Item, Line};

use crate::{
    app::{App, AppEvent, Page, Route, Start},
    platform::desktop,
    title_bar::DragStrip,
    ui::{BotShape, Button, Edge, Icon, Mark, State, Toast, cut, icon, motion, theme},
};

/// Messages are asked for this long after the last key.
pub const PAUSE: Duration = Duration::from_millis(150);

enum Said {
    /// Nothing typed.
    Idle,
    Asking,
    Found(Vec<MessageHit>),
    /// The whole line for the owner.
    Failed(String),
}

pub struct Search {
    app: Entity<App>,
    open: bool,
    /// Where the focus goes back to.
    before: Option<FocusHandle>,
    query: Entity<InputState>,
    said: Said,
    archived: Vec<Bot>,
    lines: Vec<Line>,
    at: Option<usize>,
    /// Whether `at` was chosen by hand since the last key.
    stepped: bool,
    /// Each key asks again; an answer to an older question is dropped.
    asked: u64,
    asking: Task<()>,
    restoring: Option<String>,
    scroll: ScrollHandle,
    all: FocusHandle,
    _follow: [Subscription; 2],
}

struct TheSearch(Entity<Search>);

impl Global for TheSearch {}

/// Opens it in the window.
pub fn open(cx: &mut Cx) {
    let Some(search) = cx.try_global::<TheSearch>().map(|it| it.0.clone()) else { return };
    // Not inside the action that asked for it: that may be in the middle of an update of the window.
    cx.defer(move |cx| {
        let Some(window) = cx.windows().first().copied() else { return };
        let _ = window.update(cx, |_, window, cx| search.update(cx, |search, cx| search.show(window, cx)));
    });
}

impl Search {
    /// One per window. Call once.
    pub fn install(app: Entity<App>, window: &mut Window, cx: &mut Cx) -> Entity<Self> {
        let search = cx.new(|cx| Self::new(app, window, cx));
        cx.set_global(TheSearch(search.clone()));
        search
    }

    fn new(app: Entity<App>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search bots, code tasks and messages"));
        let follow = [
            cx.subscribe_in(&query, window, |this, _, event, window, cx| match event {
                InputEvent::Change => this.typed(cx),
                InputEvent::PressEnter { .. } => this.choose(this.at, window, cx),
                _ => {}
            }),
            cx.subscribe(&app, |this, app, event, cx| {
                let back = matches!(app.read(cx).link(), LinkState::Ready { .. });
                if *event == AppEvent::Link && back && this.open && matches!(this.said, Said::Failed(_)) {
                    this.typed(cx);
                }
            }),
        ];
        Self {
            app,
            open: false,
            before: None,
            query,
            said: Said::Idle,
            archived: vec![],
            lines: lines::start(),
            at: Some(0),
            stepped: false,
            asked: 0,
            asking: Task::ready(()),
            restoring: None,
            scroll: ScrollHandle::new(),
            all: cx.focus_handle(),
            _follow: follow,
        }
    }

    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            self.before = window.focused(cx);
            self.open = true;
            self.query.update(cx, |query, cx| query.set_value("", window, cx));
            self.typed(cx);
            self.load_archived(cx);
        }
        self.query.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.open) {
            return;
        }
        self.asking = Task::ready(());
        self.asked += 1;
        self.stepped = false;
        match self.before.take() {
            Some(before) => before.focus(window, cx),
            None => window.blur(cx),
        }
        cx.notify();
    }

    /// The archived bots are few and change seldom: asked once each time it opens.
    fn load_archived(&mut self, cx: &mut Context<Self>) {
        if self.app.read(cx).older_service().is_some() {
            return;
        }
        let asked = self.app.update(cx, |app, cx| app.archived_bots(cx));
        cx.spawn(async move |this, cx| {
            let archived = asked.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.archived = archived;
                this.find(cx);
            });
        })
        .detach();
    }

    fn text(&self, cx: &Cx) -> String {
        self.query.read(cx).value().trim().to_owned()
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        self.asked += 1;
        // An older service may not search messages: that waits for its restart.
        let ask = !text.is_empty() && self.app.read(cx).older_service().is_none();
        self.said = if ask { Said::Asking } else { Said::Idle };
        self.asking = if ask { self.ask(text, self.asked, cx) } else { Task::ready(()) };
        self.find(cx);
    }

    fn ask(&self, text: String, asked: u64, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let Ok(answer) =
                this.update(cx, |this, cx| this.app.update(cx, |app, cx| app.search_messages(text, cx)))
            else {
                return;
            };
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                if this.asked == asked {
                    this.said = match answer {
                        Ok(hits) => Said::Found(hits),
                        Err(why) => Said::Failed(why),
                    };
                    this.find(cx);
                }
            });
        })
    }

    /// The lines again, keeping the one chosen with the arrows when it is still there. A first line
    /// nobody chose gives way, so Enter never acts on a line that new results pushed down.
    fn find(&mut self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let was = self.at.filter(|_| self.stepped).and_then(|at| self.lines.get(at));
        let was = was.map(|line| line.item.clone());
        self.lines = if text.is_empty() {
            lines::start()
        } else {
            let messages = match &self.said {
                Said::Found(hits) => hits.as_slice(),
                _ => &[],
            };
            lines::find(self.app.read(cx), &text, messages, &self.archived)
        };
        let kept = was.and_then(|was| self.lines.iter().position(|line| line.item == was));
        self.at = kept.or((!self.lines.is_empty()).then_some(0));
        cx.notify();
    }

    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.lines.len();
        if count == 0 {
            return;
        }
        let at = match (self.at, down) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(at), true) => (at + 1) % count,
            (Some(at), false) => (at + count - 1) % count,
        };
        self.at = Some(at);
        self.stepped = true;
        self.scroll.scroll_to_item(at);
        cx.notify();
    }

    fn choose(&mut self, at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(line) = at.and_then(|at| self.lines.get(at)).cloned() else { return };
        if let Item::Archived(bot) = line.item {
            self.restore(*bot, window, cx);
            return;
        }
        self.close(window, cx);
        self.app.update(cx, |app, cx| match line.item {
            Item::Bot(id) => app.go(Route::Bot(id), cx),
            Item::Task(id) => app.go(Route::Task(id), cx),
            Item::Message(hit) => app.go(Route::Bot(hit.bot_id), cx),
            Item::Settings(tab) => app.go(Route::Page(Page::Settings(tab)), cx),
            Item::Command(command) => run(command, app, cx),
            Item::Archived(_) => {}
        });
    }

    /// The bot comes back and opens. That can take a while.
    fn restore(&mut self, bot: Bot, window: &mut Window, cx: &mut Context<Self>) {
        if self.restoring.is_some() {
            return;
        }
        self.restoring = Some(bot.id.clone());
        cx.notify();
        let done = self.app.update(cx, |app, cx| app.restore_bot(bot.id.clone(), cx));
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.restoring = None;
                match done {
                    Ok(()) => {
                        this.archived.retain(|held| held.id != bot.id);
                        this.close(window, cx);
                        this.app.update(cx, |app, cx| app.go(Route::Bot(bot.id.clone()), cx));
                        Toast::new(format!("{} is back.", bot.name)).show(cx);
                    }
                    Err(why) => Toast::problem(why).show(cx),
                }
                this.find(cx);
            });
        })
        .detach();
    }
}

fn run(command: Command, app: &mut App, cx: &mut Context<App>) {
    match command {
        Command::New => app.go_home(Start::Bot, cx),
        Command::NewBot => app.go(Route::NewBot, cx),
        Command::NewTask => app.go_home(Start::Task, cx),
        Command::Automations => app.go(Route::Page(Page::Automations), cx),
        Command::AppsAndSkills => app.go(Route::Page(Page::AppsAndSkills), cx),
        Command::Settings => app.go(Route::Page(Page::Settings(Tab::General)), cx),
        Command::Quit => desktop(cx).quit(cx),
    }
}

impl Search {
    fn find_line(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(9.))
            .h(px(44.))
            .px(px(14.))
            .border_b_1()
            .border_color(theme.border)
            .child(icon(Icon::Search).text_color(theme.faint))
            .child(
                Input::new(&self.query)
                    .appearance(false)
                    .aria_label("Search for")
                    .flex_1()
                    .text_size(px(15.))
                    .line_height(px(22.)),
            )
            .child(div().flex_none().text_size(px(12.)).text_color(theme.faint).child("Esc"))
            .into_any_element()
    }

    fn lead(&self, line: &Line, cx: &Cx) -> AnyElement {
        let faint = theme(cx).faint;
        let id = match &line.item {
            Item::Bot(id) => Some(id.clone()),
            Item::Message(hit) => Some(hit.bot_id.clone()),
            Item::Archived(bot) => return BotShape::of(&bot.id, &bot.color, px(14.)).into_any_element(),
            _ => None,
        };
        if let Some(id) = id {
            let color = self.app.read(cx).store().bot(&id).map(|bot| bot.color.clone()).unwrap_or_default();
            return BotShape::of(&id, &color, px(14.)).into_any_element();
        }
        let shape = match &line.item {
            Item::Task(_) => Icon::Folder,
            Item::Settings(_) | Item::Command(Command::Settings) => Icon::Settings,
            Item::Command(Command::Automations) => Icon::Clock,
            Item::Command(Command::AppsAndSkills) => Icon::Grid,
            Item::Command(Command::Quit) => Icon::Close,
            _ => Icon::Edit,
        };
        icon(shape).text_color(faint).into_any_element()
    }

    fn row(&self, index: usize, line: &Line, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let chosen = self.at == Some(index);
        let restoring = matches!(&line.item, Item::Archived(bot) if self.restoring.as_ref() == Some(&bot.id));
        let trail = match &line.item {
            Item::Archived(bot) => {
                let bot = (**bot).clone();
                let button = Button::plain(SharedString::from(format!("restore-{}", bot.id)), "Restore")
                    .small()
                    .disabled(self.restoring.is_some())
                    .on_click(cx.listener(move |this, _, window, cx| this.restore(bot.clone(), window, cx)));
                let button = if restoring {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(Mark::new("restoring", State::Running).small())
                        .child(button)
                } else {
                    div().child(button)
                };
                Some(button.into_any_element())
            }
            _ => None,
        };
        let single = matches!(line.item, Item::Message(_));
        div()
            .id(("line", index))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(SharedString::from(line.name.clone()))
            .when_some(line.detail.clone(), |row, detail| row.aria_description(SharedString::from(detail)))
            .aria_selected(chosen)
            .aria_position_in_set(index + 1)
            .aria_size_of_set(self.lines.len())
            .when(chosen, |row| row.aria_active_descendant().bg(theme.menu_hover))
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(11.))
            .px(px(10.))
            .map(|row| if single { row.py(px(6.)) } else { row.h(px(32.)) })
            .rounded(theme.radius_small)
            .line_height(px(21.))
            .child(
                div()
                    .flex_none()
                    .w(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(self.lead(line, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(!single, |text| text.flex().items_center().gap(px(8.)))
                    .child(div().flex_none().max_w_full().truncate().child(line.name.clone()))
                    .when_some(line.detail.clone(), |text, detail| {
                        let detail = div().min_w_0().truncate().text_color(theme.faint).child(detail);
                        text.child(if single {
                            detail.text_size(px(13.)).line_height(px(19.)).text_color(theme.muted)
                        } else {
                            detail
                        })
                    }),
            )
            .children(trail)
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.at != Some(index) {
                    this.at = Some(index);
                    this.stepped = true;
                    cx.notify();
                }
            }))
            .active(motion::press)
            .on_click(cx.listener(move |this, _, window, cx| this.choose(Some(index), window, cx)))
            .into_any_element()
    }

    /// A quiet line in place of results.
    fn note(id: &'static str, text: impl Into<SharedString>, busy: bool, cx: &Cx) -> AnyElement {
        let text = text.into();
        div()
            .id(id)
            .test_support()
            .role(Role::Status)
            .aria_label(text.clone())
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(8.))
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(theme(cx).muted)
            .when(busy, |note| note.child(Mark::new("asking", State::Thinking).small()))
            .child(div().min_w_0().child(text))
            .into_any_element()
    }

    fn results(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows: Vec<AnyElement> = vec![];
        let mut group = "";
        // Where messages would stand, the line that says they are looked for or could not be.
        let mut noted = self.lines.iter().any(|line| matches!(line.item, Item::Message(_)));
        for (index, line) in self.lines.iter().enumerate() {
            if !noted && !matches!(line.item, Item::Bot(_) | Item::Task(_)) {
                noted = true;
                rows.extend(self.messages_note(cx));
            }
            if line.group != group {
                group = line.group;
                rows.push(heading(group, rows.is_empty(), cx));
            }
            rows.push(self.row(index, line, cx));
        }
        if !noted {
            rows.extend(self.messages_note(cx));
        }
        if self.lines.is_empty() && matches!(self.said, Said::Idle | Said::Found(_)) {
            let nothing = format!("Nothing found for \u{201c}{}\u{201d}.", self.text(cx));
            rows.push(Self::note("nothing", nothing, false, cx));
        }
        let theme = theme(cx);
        let list = div()
            .id("results")
            .test_support()
            .role(Role::ListBox)
            .aria_label("Results")
            .flex()
            .flex_col()
            .p(px(6.))
            .max_h(px(420.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows);
        div()
            .relative()
            .min_h_0()
            .flex()
            .flex_col()
            .child(list)
            .child(div().absolute().inset_0().child(cut(&self.scroll, Edge::Top, theme.border)).child(cut(
                &self.scroll,
                Edge::Bottom,
                theme.border,
            )))
            .into_any_element()
    }

    /// Where messages would stand: they are being looked for, or could not be.
    fn messages_note(&self, cx: &Cx) -> Option<AnyElement> {
        match &self.said {
            Said::Asking => Some(Self::note("asking-messages", "Looking in messages", true, cx)),
            Said::Failed(said) => Some(Self::note("messages-failed", said.clone(), false, cx)),
            _ => None,
        }
    }
}

fn heading(name: &'static str, first: bool, cx: &Cx) -> AnyElement {
    div()
        .id(name)
        .test_support()
        .role(Role::Label)
        .aria_label(name)
        .pt(px(if first { 4. } else { 9. }))
        .pb(px(3.))
        .px(px(10.))
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(theme(cx).faint)
        .child(name)
        .into_any_element()
}

impl Render for Search {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        let (find, results) = (self.find_line(cx), self.results(cx));
        let theme = theme(cx);
        let border = if theme.dark { theme.input } else { theme.border };
        let panel = div()
            .id("search-panel")
            .test_support()
            .role(Role::Dialog)
            .aria_label("Search")
            .occlude()
            .relative()
            .flex()
            .flex_col()
            .w(px(560.).min(window.viewport_size().width - px(32.)))
            .max_h(window.viewport_size().height - px(120.))
            .rounded(theme.radius_large)
            .border_1()
            .border_color(border)
            .bg(theme.popover)
            .shadow(theme.shadow.to_vec())
            .font_weight(FontWeight::NORMAL)
            .child(find)
            .child(results);
        let veil = div()
            .id("search-veil")
            .absolute()
            .inset_0()
            .occlude()
            .bg(theme.veil)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(88.))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                cx.stop_propagation();
                this.step(false, cx);
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                cx.stop_propagation();
                this.step(true, cx);
            }))
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.close(window, cx)))
            .child(veil)
            .child(DragStrip)
            .child(motion::rise(panel, "search-open"))
            .focus_trap("search-trap", &self.all)
            .into_any_element()
    }
}
