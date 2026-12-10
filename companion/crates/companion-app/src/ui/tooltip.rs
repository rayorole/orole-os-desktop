//! Only for what the screen does not say already: a control without text, why it is off, a name that is cut off.

use std::time::Duration;

use gpui_kit::{
    AnyView, App, AppContext, Context, Empty, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, TextLayout, Window, div, px,
};

use super::{motion, theme};

const DELAY: Duration = Duration::from_millis(500);

struct Hint(SharedString);

impl Render for Hint {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let hint = div()
            .relative()
            .max_w(px(280.))
            .px(px(9.))
            .py(px(5.))
            .rounded(theme.radius_small)
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow(theme.shadow.to_vec())
            .font_family(theme.sans.clone())
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(theme.foreground)
            .child(self.0.clone());
        motion::rise(hint, "hint")
    }
}

pub fn tooltip<E: StatefulInteractiveElement>(element: E, text: impl Into<SharedString>) -> E {
    let text = text.into();
    let build = move |_: &mut Window, cx: &mut App| -> AnyView { cx.new(|_| Hint(text.clone())).into() };
    element.tooltip(build).tooltip_show_delay(DELAY)
}

/// Shows `full` only when `drawn`, the same text on the screen, was cut.
pub(super) fn tooltip_if_cut<E: StatefulInteractiveElement>(
    element: E,
    full: SharedString,
    drawn: TextLayout,
) -> E {
    let build = move |_: &mut Window, cx: &mut App| -> AnyView {
        if drawn.text() == full { cx.new(|_| Empty).into() } else { cx.new(|_| Hint(full.clone())).into() }
    };
    element.tooltip(build).tooltip_show_delay(DELAY)
}
