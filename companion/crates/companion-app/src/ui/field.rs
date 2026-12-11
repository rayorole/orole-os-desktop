//! A named text field, on one line or more.

use gpui_kit::{
    App, Entity, FocusHandle, Focusable, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window,
    component::input::{Input, InputState, Textarea, TextareaState},
    div,
    prelude::FluentBuilder,
    px,
};

use super::{control::DISABLED, theme};

enum Text {
    Line(Entity<InputState>),
    Area(Entity<TextareaState>),
}

#[derive(IntoElement)]
pub struct Field {
    name: SharedString,
    text: Text,
    detail: Option<SharedString>,
    problem: Option<SharedString>,
    disabled: bool,
}

impl Field {
    pub fn new(name: impl Into<SharedString>, text: &Entity<InputState>) -> Self {
        Self {
            name: name.into(),
            text: Text::Line(text.clone()),
            detail: None,
            problem: None,
            disabled: false,
        }
    }

    /// As high as the rows of `text`.
    pub fn area(name: impl Into<SharedString>, text: &Entity<TextareaState>) -> Self {
        Self {
            name: name.into(),
            text: Text::Area(text.clone()),
            detail: None,
            problem: None,
            disabled: false,
        }
    }

    /// Quiet text under the name.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// What is wrong with the text, and what to do about it.
    pub fn problem(mut self, problem: Option<SharedString>) -> Self {
        self.problem = problem;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    fn focus(&self, cx: &App) -> FocusHandle {
        match &self.text {
            Text::Line(text) => text.focus_handle(cx),
            Text::Area(text) => text.focus_handle(cx),
        }
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = theme(cx);
        let line = match (&self.problem, self.focus(cx).is_focused(window)) {
            (Some(_), _) => theme.destructive,
            (None, true) => theme.typing,
            (None, false) => theme.input,
        };
        let read_out = match &self.problem {
            Some(problem) => format!("{}. {problem}", self.name).into(),
            None => self.name.clone(),
        };
        let input = match &self.text {
            Text::Line(text) => Input::new(text)
                .appearance(false)
                .disabled(self.disabled)
                .aria_label(read_out)
                .min_h(px(35.))
                .px(px(10.))
                .text_size(px(14.))
                .line_height(px(21.))
                .into_any_element(),
            Text::Area(text) => Textarea::new(text)
                .appearance(false)
                .disabled(self.disabled)
                .aria_label(read_out)
                .text_size(px(14.))
                .line_height(px(21.))
                .into_any_element(),
        };
        let small = |text, color| div().text_size(px(13.)).line_height(px(20.)).text_color(color).child(text);
        div()
            .flex()
            .flex_col()
            .when(self.disabled, |field| field.opacity(DISABLED))
            .child(div().line_height(px(21.)).child(self.name))
            .when_some(self.detail, |field, detail| field.child(small(detail, theme.muted)))
            .child(
                div()
                    .mt(px(8.))
                    .w_full()
                    .rounded(theme.radius_small)
                    .border_1()
                    .border_color(line)
                    .bg(theme.background)
                    .child(input),
            )
            .when_some(self.problem, |field, problem| {
                field.child(small(problem, theme.destructive).mt(px(6.)))
            })
    }
}
