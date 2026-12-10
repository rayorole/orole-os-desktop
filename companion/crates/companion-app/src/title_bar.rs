//! The top of the window, which Companion draws itself.

use gpui_kit::{
    App, Div, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, WindowControlArea, base::TestSupportExt, div,
    px, svg,
};

use crate::{
    shell::Search,
    ui::{Button, Icon, Logo, theme},
};

/// `platform` finds the buttons by these sizes too.
pub const BUTTON_WIDTH: f32 = 42.;
pub const BUTTON_HEIGHT: f32 = 40.;
/// Keep the heads of pages out of this part on the right.
pub const BUTTONS: Pixels = px(BUTTON_WIDTH * 3. + 8.);
pub const HEIGHT: Pixels = px(44.);

/// The part of the window to drag it by. A double click makes the window as large as the screen, or small again.
#[derive(IntoElement)]
pub struct DragStrip;

impl RenderOnce for DragStrip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().absolute().top_0().left_0().right_0().h(HEIGHT).window_control_area(WindowControlArea::Drag)
    }
}

/// Put a control that lies over a [`DragStrip`] in this: a press there would drag the window.
pub fn over_strip(control: impl IntoElement) -> Div {
    div().flex_none().occlude().child(control)
}

/// The companion, its name and Search, at the top of the sidebar.
#[derive(IntoElement)]
pub struct Brand;

impl RenderOnce for Brand {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(9.))
            .h(px(48.))
            .flex_none()
            .pl(px(15.))
            .pr(px(8.))
            .text_size(px(14.5))
            .font_weight(FontWeight::MEDIUM)
            .child(Logo(px(20.)))
            .child(div().flex_1().child("Companion"))
            .child(over_strip(
                Button::icon("search", Icon::Search, "Search")
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(Search), cx)),
            ))
    }
}

/// Minimise, maximise and close. Windows itself handles the clicks, and shows its snap layouts over the second.
#[derive(IntoElement)]
pub struct CaptionButtons;

impl RenderOnce for CaptionButtons {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = theme(cx);
        let (rest, strong) = (theme.muted, theme.foreground);
        let button = |name: &'static str, shape: &str, area, (fill, over): (Hsla, Hsla)| {
            let group = SharedString::from(name);
            let glyph = format!(
                concat!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" fill="none" "##,
                    r##"stroke="#000" stroke-width="1">{}</svg>"##
                ),
                shape
            );
            div()
                .id(name)
                .group(group.clone())
                .test_support()
                .role(Role::Button)
                .aria_label(name)
                .w(px(BUTTON_WIDTH))
                .h(px(BUTTON_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .window_control_area(area)
                .hover(move |style| style.bg(fill))
                .active(move |style| style.bg(fill.opacity(0.8)))
                .child(
                    svg()
                        .size(px(10.))
                        .data(glyph.as_bytes())
                        .text_color(rest)
                        .group_hover(group, move |style| style.text_color(over)),
                )
        };
        let quiet = (theme.accent, strong);
        let (resize, squares) = if window.is_maximized() {
            ("Restore", r##"<rect x=".5" y="2.5" width="7" height="7"/><path d="M2.5 2.5v-2h7v7h-2"/>"##)
        } else {
            ("Maximise", r##"<rect x=".5" y=".5" width="9" height="9"/>"##)
        };
        div()
            .absolute()
            .top_0()
            .right_0()
            .flex()
            .child(button("Minimise", r##"<path d="M0 5.5h10"/>"##, WindowControlArea::Min, quiet))
            .child(button(resize, squares, WindowControlArea::Max, quiet))
            .child(button(
                "Close",
                r##"<path d="M0 0l10 10M10 0L0 10"/>"##,
                WindowControlArea::Close,
                (theme.destructive, theme.background),
            ))
    }
}
