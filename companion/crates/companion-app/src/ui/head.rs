//! The head of a page about one thing, in the strip by which the window is dragged.

use gpui_kit::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, base::TestSupportExt, div,
    prelude::FluentBuilder, px,
};

use super::theme;
use crate::title_bar::{BUTTONS, HEIGHT};

#[derive(IntoElement)]
pub struct Head {
    name: SharedString,
    kind: SharedString,
    lead: Option<AnyElement>,
    detail: Option<SharedString>,
    aside: bool,
}

impl Head {
    /// `kind` is read out after the name, such as "bot".
    pub fn new(name: impl Into<SharedString>, kind: impl Into<SharedString>) -> Self {
        Self { name: name.into(), kind: kind.into(), lead: None, detail: None, aside: false }
    }

    /// The shape of a bot.
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }

    /// In quiet text, such as the project of a task.
    pub fn detail(mut self, detail: Option<SharedString>) -> Self {
        self.detail = detail;
        self
    }

    /// Leaves room on the left for the button that shows the sidebar.
    pub fn aside(mut self, aside: bool) -> Self {
        self.aside = aside;
        self
    }
}

impl RenderOnce for Head {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = theme(cx);
        let name = div()
            .min_w_0()
            .ml(px(if self.lead.is_some() { 10. } else { 6. }))
            .truncate()
            .font_weight(FontWeight::MEDIUM)
            .child(self.name.clone());
        div()
            .id("head")
            .test_support()
            .role(Role::Heading)
            .aria_label(format!("{}, {}", self.name, self.kind))
            .flex_none()
            .flex()
            .items_center()
            .h(HEIGHT)
            .pl(px(if self.aside { 42. } else { 16. }))
            .pr(BUTTONS)
            .children(self.lead)
            .child(name)
            .when_some(self.detail, |head, detail| {
                head.child(
                    div()
                        .flex_none()
                        .max_w(px(200.))
                        .truncate()
                        .ml(px(12.))
                        .text_color(theme.faint)
                        .child(detail),
                )
            })
    }
}
