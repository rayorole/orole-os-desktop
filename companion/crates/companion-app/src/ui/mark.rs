//! What a bot or a task is doing, as a small mark. Always say it in words too.

use gpui_kit::base::TestSupportExt;
use gpui_kit::{
    App, AppContext, Context, ElementId, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    RenderOnce, Role, StatefulInteractiveElement, Styled, Transformation, Window, div, percentage, point, px,
    svg,
};

use super::{motion, theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Thinking,
    Running,
    Writing,
    /// For the owner.
    Waiting,
    /// Not looked at yet.
    Failed,
    /// Done, and not looked at yet.
    New,
    Idle,
}

impl State {
    pub const ALL: [Self; 7] =
        [Self::Thinking, Self::Running, Self::Writing, Self::Waiting, Self::Failed, Self::New, Self::Idle];

    pub fn name(self) -> &'static str {
        match self {
            Self::Thinking => "Thinking",
            Self::Running => "Running",
            Self::Writing => "Writing",
            Self::Waiting => "Needs you",
            Self::Failed => "Failed",
            Self::New => "New",
            Self::Idle => "Idle",
        }
    }
}

/// A circle that fills this share of its box.
fn dot_of(share: f32) -> String {
    let r = 4. * share;
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><circle cx="4" cy="4" r="{r}"/></svg>"##
    )
}

const HALF: &str = concat!(
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.6" "##,
    r##"stroke-linecap="round"><path d="M3.48 3.48A6.4 6.4 0 0112.52 12.52"/></svg>"##,
);
const QUARTER: &str = concat!(
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.9" "##,
    r##"stroke-linecap="round"><path d="M3.48 3.48A6.4 6.4 0 0112.52 3.48"/></svg>"##,
);
const RING: &str = concat!(
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.6">"##,
    r##"<circle cx="8" cy="8" r="6.4"/></svg>"##,
);

/// The sizes of the dot while it breathes.
const STEPS: f32 = 24.;

/// In 16 px. Only this mark is drawn again while it moves.
#[derive(IntoElement)]
pub struct Mark {
    id: ElementId,
    state: State,
    small: bool,
}

impl Mark {
    pub fn new(id: impl Into<ElementId>, state: State) -> Self {
        Self { id: id.into(), state, small: false }
    }

    /// A lighter ring for the sidebar, where many can turn at once.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
}

impl RenderOnce for Mark {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Not `use_keyed_state`: that draws the whole view around the mark again with every step.
        let view = window.with_global_id(self.id, |id, window| {
            window.with_element_state(id, |view: Option<Entity<Moving>>, _| {
                let view =
                    view.unwrap_or_else(|| cx.new(|_| Moving { state: self.state, small: self.small }));
                (view.clone(), view)
            })
        });
        view.update(cx, |view, cx| {
            if view.state != self.state {
                view.state = self.state;
                cx.notify();
            }
        });
        div().flex_none().size(px(16.)).child(view)
    }
}

struct Moving {
    state: State,
    small: bool,
}

/// How far a round of `seconds` is, 0 to 1.
fn round(time: f32, seconds: f32) -> f32 {
    (time / seconds).fract()
}

impl Render for Moving {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let moves = matches!(self.state, State::Thinking | State::Running | State::Writing);
        let time = if moves { motion::beat(30., window, cx) } else { None };
        let theme = theme(cx);
        // A moving `div` would jump from pixel to pixel; a picture does not.
        let circle = |size: f32, share, color| {
            svg().flex_none().size(px(size)).data(dot_of(share).as_bytes()).text_color(color)
        };
        let dot = |size, color| circle(size, 1., color);
        let mark = div()
            .id("mark")
            .test_support()
            .role(Role::Image)
            .aria_label(self.state.name())
            .relative()
            .size(px(16.))
            .flex()
            .items_center()
            .justify_center();
        match self.state {
            State::Thinking => {
                let small = time.map_or(0., |time| breath(round(time, 1.6)));
                // A picture made much smaller gets square, so each of a few steps has its own.
                let share = 1. - 0.5 * (small * STEPS).round() / STEPS;
                let faded = Transformation::alpha(1. - 0.4 * small);
                mark.child(circle(8., share, theme.brand).with_transformation(faded))
            }
            State::Running => {
                let edge = px(if self.small { 1.5 } else { 0. });
                let layer = |shape: &str| svg().absolute().inset(edge).data(shape.as_bytes());
                let arc = if self.small { QUARTER } else { HALF };
                let turn = Transformation::rotate(percentage(time.map_or(0., |time| round(time, 0.9))));
                mark.child(layer(RING).text_color(theme.input))
                    .child(layer(arc).text_color(theme.brand).with_transformation(turn))
            }
            State::Writing => mark.children((0..3).map(|index| {
                let up = time.map_or(0., |time| hop(round(time - index as f32 * 0.12 + 0.9, 0.9)));
                let shape = Transformation::translate(point(px(0.), px(-4. * up)));
                let left = px(index as f32 * 6.);
                dot(4., theme.brand).absolute().left(left).top(px(6.)).with_transformation(shape)
            })),
            State::Waiting | State::Failed => mark.child(dot(8., theme.attention)),
            State::New => mark.child(dot(7., theme.brand)),
            State::Idle => mark.child(dot(5., theme.input)),
        }
    }
}

/// 0 at both ends of the round, 1 halfway.
fn breath(at: f32) -> f32 {
    0.5 - 0.5 * (at * std::f32::consts::TAU).cos()
}

/// Up and down again in the first 80% of the round, then a rest.
fn hop(at: f32) -> f32 {
    if at < 0.8 { breath(at / 0.8) } else { 0. }
}
