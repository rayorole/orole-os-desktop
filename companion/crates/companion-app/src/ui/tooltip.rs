//! Only for what the screen does not say already: a control without text, why it is off, a name that is cut off.
//! A hint never covers what it explains.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_kit::{
    Anchor, AnyView, App, AppContext, Bounds, Context, Empty, InteractiveElement, IntoElement, ParentElement,
    Pixels, Render, Role, SharedString, StatefulInteractiveElement, Styled, TextLayout, Window, anchored,
    base::TestSupportExt, canvas, div, point, px,
};

use super::{motion, theme};

const DELAY: Duration = Duration::from_millis(500);

/// From a control to the hint below it.
const BELOW: Pixels = px(6.);
/// From a line of a list to the hint beside that list: over its edge of 8 px or less.
const ASIDE: Pixels = px(15.);

/// Where something was drawn last.
pub(super) type Place = Rc<Cell<Bounds<Pixels>>>;

/// A child that keeps `place` up to date with the element it is in.
pub(super) fn watch(place: &Place) -> impl IntoElement + use<> {
    let place = place.clone();
    canvas(move |bounds, _, _| place.set(bounds), |_, _, _, _| {}).absolute().inset_0()
}

#[derive(Clone, Copy)]
enum Side {
    Below,
    Aside,
}

struct Hint {
    text: SharedString,
    of: Bounds<Pixels>,
    side: Side,
}

impl Render for Hint {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let hint = div()
            .id("hint")
            .test_support()
            .role(Role::Tooltip)
            .aria_label(self.text.clone())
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
            .child(div().line_clamp(3).text_ellipsis().child(self.text.clone()));
        let placed = match self.side {
            Side::Below => anchored()
                .attach(self.of, Anchor::BottomCenter)
                .anchor(Anchor::TopCenter)
                .offset(point(px(0.), BELOW)),
            Side::Aside => anchored()
                .attach(self.of, Anchor::TopRight)
                .anchor(Anchor::TopLeft)
                .offset(point(ASIDE, px(0.))),
        };
        let placed = placed.snap_to_window_with_margin(px(8.)).child(motion::rise(hint, "hint"));
        // GPUI puts this at the pointer, without any room of its own.
        div().child(div().absolute().w(window.viewport_size().width).child(placed))
    }
}

/// `text` is asked for when it is time to show it.
fn show<E: StatefulInteractiveElement>(
    element: E,
    of: Place,
    side: Side,
    text: impl Fn() -> Option<SharedString> + 'static,
) -> E {
    let build = move |_: &mut Window, cx: &mut App| -> AnyView {
        match text() {
            Some(text) => cx.new(|_| Hint { text, of: of.get(), side }).into(),
            None => cx.new(|_| Empty).into(),
        }
    };
    element.tooltip(build).tooltip_show_delay(DELAY)
}

fn if_cut(full: SharedString, drawn: TextLayout) -> impl Fn() -> Option<SharedString> {
    move || (drawn.text() != full).then(|| full.clone())
}

/// Below the element.
pub fn tooltip<E: StatefulInteractiveElement + ParentElement>(
    element: E,
    text: impl Into<SharedString>,
) -> E {
    let (place, text) = (Place::default(), text.into());
    show(element.child(watch(&place)), place, Side::Below, move || Some(text.clone()))
}

/// For a line of a menu: the hint stands beside the menu, not over the next line.
pub(super) fn tooltip_aside<E: StatefulInteractiveElement + ParentElement>(
    element: E,
    text: SharedString,
) -> E {
    let place = Place::default();
    show(element.child(watch(&place)), place, Side::Aside, move || Some(text.clone()))
}

/// Shows `full` only when `drawn`, the same text on the screen, was cut.
pub(super) fn tooltip_if_cut<E: StatefulInteractiveElement + ParentElement>(
    element: E,
    full: SharedString,
    drawn: TextLayout,
) -> E {
    let place = Place::default();
    show(element.child(watch(&place)), place, Side::Below, if_cut(full, drawn))
}

/// The same for a name in a line of a list. `line` is where that whole line is.
pub(super) fn tooltip_if_cut_in<E: StatefulInteractiveElement>(
    name: E,
    line: Place,
    full: SharedString,
    drawn: TextLayout,
) -> E {
    show(name, line, Side::Aside, if_cut(full, drawn))
}
