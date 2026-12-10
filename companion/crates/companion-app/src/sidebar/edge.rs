//! The right edge of the sidebar, to make it wider or narrower.

use gpui_kit::{
    Context, CursorStyle, DispatchPhase, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Role, StatefulInteractiveElement,
    Styled, Window, base::TestSupportExt, canvas, div, prelude::FluentBuilder, px,
};

use super::Sidebar;
use crate::{
    app::UiSettings,
    ui::{control, theme},
};

/// For one press of an arrow key.
const STEP: f32 = 10.;
/// How far it reaches over the page, so that the scrollbar beside it stays free.
const OUT: Pixels = px(3.);

#[derive(Clone, Copy)]
pub(super) struct Drag {
    /// From the pointer to the edge.
    off: f32,
    width: f32,
}

impl Sidebar {
    /// Saved only when it is let go.
    pub(super) fn width(&self, cx: &gpui_kit::App) -> f32 {
        self.drag.map_or_else(|| self.app.read(cx).ui().sidebar_width(), |drag| drag.width)
    }

    fn set_width(&self, width: f32, cx: &mut Context<Self>) {
        self.app.update(cx, |app, cx| app.change_ui(move |ui| ui.set_sidebar_width(width), cx));
    }

    fn drag_to(&mut self, x: f32, cx: &mut Context<Self>) {
        if let Some(drag) = &mut self.drag {
            drag.width = UiSettings::fit_sidebar(x + drag.off);
            cx.notify();
        }
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            self.set_width(drag.width, cx);
            cx.notify();
        }
    }

    pub(super) fn edge(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let focus = control::focus_of(&"edge".into(), window, cx);
        let keys = focus.is_focused(window) && window.last_input_was_keyboard();
        let theme = theme(cx);
        let over = theme.input;
        let line = div().absolute().top_0().bottom_0().right(OUT).w(px(2.));
        let line = match (keys, self.drag) {
            (true, _) => line.bg(theme.focus),
            (_, Some(_)) => line.bg(theme.typing),
            _ => line.group_hover("edge", move |style| style.bg(over)),
        };
        div()
            .id("edge")
            .group("edge")
            .test_support()
            .role(Role::Splitter)
            .aria_label("Sidebar width")
            .aria_numeric_value(f64::from(self.width(cx)))
            .track_focus(&focus.tab_stop(true))
            .absolute()
            .top_0()
            .bottom_0()
            .right(-OUT)
            .w(px(4.) + OUT)
            .occlude()
            .cursor_col_resize()
            .child(line)
            .when(self.drag.is_some(), |edge| edge.child(self.follow_pointer(cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    if event.click_count == 2 {
                        return this.set_width(UiSettings::SIDEBAR, cx);
                    }
                    let width = this.width(cx);
                    this.drag = Some(Drag { off: width - f32::from(event.position.x), width });
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let by = match event.keystroke.key.as_str() {
                    "left" => -STEP,
                    "right" => STEP,
                    _ => return,
                };
                if !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    this.set_width(this.width(cx) + by, cx);
                }
            }))
    }

    /// The pointer may go anywhere, also out of the window.
    fn follow_pointer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        let listen = move |_, (), window: &mut Window, _: &mut gpui_kit::App| {
            window.set_window_cursor_style(CursorStyle::ResizeColumn);
            let moved = this.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                cx.stop_propagation();
                moved.update(cx, |this, cx| match event.pressed_button {
                    Some(MouseButton::Left) => this.drag_to(event.position.x.into(), cx),
                    // It was let go where the window did not see it.
                    _ => this.let_go(cx),
                });
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    this.update(cx, |this, cx| this.let_go(cx));
                }
            });
        };
        canvas(|_, _, _| {}, listen).absolute().size_0()
    }
}
