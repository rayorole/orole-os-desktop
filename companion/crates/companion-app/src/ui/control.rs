//! What all controls share.

use gpui_kit::{App, Div, ElementId, FocusHandle, Pixels, Styled, Window, div, prelude::FluentBuilder, px};

use super::theme;

pub const DISABLED: f32 = 0.45;

/// The focus of the control with this id, kept for as long as it is drawn.
pub fn focus_of(id: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    let key = ElementId::from((id.clone(), "focus"));
    window.use_keyed_state(key, cx, |_, cx| cx.focus_handle()).read(cx).clone()
}

/// A ring around the control, when the keyboard put the focus there. The control must be `relative`.
pub fn ring(focus: &FocusHandle, radius: Pixels, border: bool, window: &Window, cx: &App) -> Option<Div> {
    let shown = focus.is_focused(window) && window.last_input_was_keyboard();
    shown.then(|| ring_around(radius, border, cx))
}

pub fn ring_around(radius: Pixels, border: bool, cx: &App) -> Div {
    // A child is placed inside the border of its parent.
    let out = px(if border { -4. } else { -3. });
    div()
        .absolute()
        .inset(out)
        .border_2()
        .border_color(theme(cx).focus)
        .map(|ring| if radius > px(0.) { ring.rounded(radius + px(3.)) } else { ring })
}
