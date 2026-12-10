//! Draws the lines of the list.

use companion_state::{Mark as Marked, Row as Item, Target};
use gpui_kit::{
    AnyElement, App, Bounds, Context, HoverListenerMode, InteractiveElement, IntoElement, ParentElement,
    Pixels, Role, SharedString, StatefulInteractiveElement, Styled, Window, base::TestSupportExt, canvas,
    component::scroll::Scrollbar, div, fill, prelude::FluentBuilder, px,
};

use super::{
    Sidebar,
    lines::{GAP, Line, Section, Spot},
};
use crate::{
    app::{Route, Start},
    ui::{BotShape, Button, Glide, Icon, Mark, ROW_HEIGHT, Row, State, icon, theme},
};

/// What is drawn above and below the part in view.
const SPARE: f32 = 100.;

fn state(mark: Marked) -> Option<State> {
    match mark {
        Marked::None => None,
        Marked::New => Some(State::New),
        Marked::Working => Some(State::Running),
        Marked::Failed => Some(State::Failed),
        Marked::NeedsYou => Some(State::Waiting),
    }
}

fn mark(id: &str, state: State) -> Mark {
    Mark::new(SharedString::from(format!("mark-{id}")), state).small()
}

impl Sidebar {
    pub(super) fn list(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let from = -f32::from(self.scroll.offset().y);
        let to = from + f32::from(window.viewport_size().height);
        let spots = self.lines.spots();
        let keys = self.focus.is_focused(window) && window.last_input_was_keyboard();
        let at = if keys { self.place(&spots, cx) } else { None };
        let selected = self.app.read(cx).target().and_then(|target| self.lines.top_of(&Spot::Row(target)));

        let in_view = self.lines.between(from - SPARE, to + SPARE);
        // Without its row, the text field would lose the focus.
        let typed = self.rename.as_ref().and_then(|rename| {
            self.lines.index_of(&Spot::Row(rename.target.clone())).filter(|index| !in_view.contains(index))
        });
        let drawn = in_view.chain(typed).map(|index| {
            let (line, top) = self.lines.get(index);
            div().absolute().top(px(top)).left_0().right_0().child(self.line(line, &spots, at, cx))
        });
        let all = div()
            .relative()
            .h(px(self.lines.height()))
            .when_some(selected, |all, top| {
                all.child(Glide::new(("glide-in-list", self.moved), px(top), ROW_HEIGHT))
            })
            .children(drawn.collect::<Vec<_>>());
        let list = div()
            .id("list")
            .test_support()
            .role(Role::ListBox)
            .aria_label("Bots and code tasks")
            .track_focus(&self.focus.clone().tab_stop(true))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(8.))
            .pb(px(10.))
            .child(all)
            .on_key_down(cx.listener(Self::on_key))
            // A key does not move the pointer away.
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(cx.listener(|this, over, _, cx| {
                this.over = *over;
                this.refresh(cx);
            }));
        // Between the rows and the edge, over neither.
        let bar = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right(px(-3.))
            .child(Scrollbar::vertical(&self.scroll));
        div().relative().flex_1().min_h_0().mt(px(GAP)).child(list).child(self.more_below(cx)).child(bar)
    }

    /// A line where the list is cut off, as long as more follows below it.
    fn more_below(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (scroll, color) = (self.scroll.clone(), theme(cx).border);
        let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            if scroll.max_offset().y + scroll.offset().y >= px(1.) {
                window.paint_quad(fill(bounds, color));
            }
        };
        canvas(|_, _, _| {}, paint).absolute().bottom_0().left_0().right_0().h(px(1.))
    }

    fn line(&self, line: &Line, spots: &[Spot], at: Option<usize>, cx: &mut Context<Self>) -> AnyElement {
        let place = line.spot().and_then(|spot| spots.iter().position(|other| *other == spot));
        let listed = |row: Row| match place {
            Some(place) => row.listed(at == Some(place), place, spots.len()),
            None => row,
        };
        let text = |name: SharedString| {
            div()
                .id(SharedString::from(format!("line-{name}")))
                .test_support()
                .role(Role::Label)
                .aria_label(name.clone())
                .flex()
                .items_center()
                .gap(px(9.))
                .h(px(line.height()))
                .px(px(8.))
        };
        match line {
            Line::Head(section) => self.head(*section, cx).into_any_element(),
            Line::Empty(section) => {
                let name = match section {
                    Section::Bots => "No bots yet",
                    Section::Tasks => "No code tasks yet",
                };
                text(name.into()).text_color(theme(cx).faint).child(name).into_any_element()
            }
            Line::Project(name) => text(name.into())
                .child(icon(Icon::Folder).text_color(theme(cx).faint))
                .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                .into_any_element(),
            Line::Older => {
                let name = if self.older { "Hide older" } else { "Show older" };
                listed(Row::new("older", name).lead(div()))
                    .on_click(cx.listener(|this, _, _, cx| this.open(&Spot::Older, cx)))
                    .into_any_element()
            }
            Line::Row { row, project } => match &self.rename {
                Some(rename) if rename.target == row.target => {
                    rename.draw(self.lead(row, cx), cx).into_any_element()
                }
                _ => listed(self.row(row, project.as_deref(), cx)).into_any_element(),
            },
        }
    }

    fn head(&self, section: Section, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (name, new) = match section {
            Section::Bots => ("Bots", "New bot"),
            Section::Tasks => ("Code tasks", "New code task"),
        };
        let add = Button::icon(new, Icon::Plus, new).small().on_click(cx.listener(move |this, _, _, cx| {
            this.app.update(cx, |app, cx| match section {
                Section::Bots => app.go(Route::NewBot, cx),
                Section::Tasks => app.go_home(Start::Task, cx),
            });
        }));
        div()
            .id(name)
            .test_support()
            .role(Role::Heading)
            .aria_label(name)
            .flex()
            .items_center()
            .justify_between()
            .mt(px(Line::Head(section).height() - 28.))
            .h(px(28.))
            .pl(px(8.))
            .text_size(px(13.))
            .text_color(theme(cx).faint)
            .child(name)
            .child(add)
    }

    /// The shape of a bot, or the mark of a task.
    fn lead(&self, row: &Item, cx: &gpui_kit::App) -> AnyElement {
        match &row.target {
            Target::Bot(id) => {
                let bot = self.app.read(cx).store().bot(id);
                BotShape::of(id, bot.map_or("", |bot| &bot.color), px(14.)).into_any_element()
            }
            Target::Task(id) => mark(id, state(row.mark).unwrap_or(State::Idle)).into_any_element(),
        }
    }

    fn row(&self, row: &Item, project: Option<&str>, cx: &mut Context<Self>) -> Row {
        let target = row.target.clone();
        let is_bot = matches!(target, Target::Bot(_));
        let state = state(row.mark);
        let said: Vec<&str> = project.into_iter().chain(state.map(State::name)).collect();
        let open = self.menu_of.as_ref() == Some(&target);
        let more = (open || self.over_row.as_ref() == Some(&target)).then(|| self.more(&target, open, cx));
        let mark = state.filter(|_| is_bot).map(|state| mark(target.id(), state));
        let trail = (more.is_some() || mark.is_some()).then(|| {
            // Without a mark the dots stand where it would be.
            let aside = mark.is_none();
            let more = more.map(|more| div().when(aside, |more| more.mr(px(-5.))).child(more));
            div().flex().items_center().gap(px(2.)).children(more).children(mark)
        });
        let id = SharedString::from(format!("{}-{}", if is_bot { "bot" } else { "task" }, target.id()));
        let (clicked, asked, under) = (target.clone(), target.clone(), target.clone());
        Row::new(id, row.name.clone())
            .lead(self.lead(row, cx))
            .when_some(trail, Row::trail)
            .when(!said.is_empty(), |row| row.state(said.join(". ")))
            .when(is_bot, Row::strong)
            .unread(row.mark == Marked::New)
            .selected(self.app.read(cx).target().as_ref() == Some(&target))
            .lit(open)
            .on_hover(cx.listener(move |this, over, _, cx| {
                if *over {
                    this.over_row = Some(under.clone());
                } else if this.over_row.as_ref() == Some(&under) {
                    this.over_row = None;
                }
                cx.notify();
            }))
            .on_menu(cx.listener(move |this, at, window, cx| {
                this.open_menu(&asked, Bounds::new(*at, Default::default()), window, cx);
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.open(&Spot::Row(clicked.clone()), cx)))
    }
}
