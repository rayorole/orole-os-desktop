//! Shows that a list goes on past the part in view.

use gpui_kit::{Bounds, Hsla, IntoElement, Pixels, ScrollHandle, Styled, canvas, fill, px};

#[derive(Clone, Copy, PartialEq)]
pub enum Edge {
    Top,
    Bottom,
}

/// A line where a list is cut off, as long as more follows there. Draw it over the list, in the same box.
pub fn cut(scroll: &ScrollHandle, edge: Edge, color: Hsla) -> impl IntoElement + use<> {
    let scroll = scroll.clone();
    let line = canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, (), window, _| {
            let hidden = match edge {
                Edge::Top => -scroll.offset().y,
                Edge::Bottom => scroll.max_offset().y + scroll.offset().y,
            };
            if hidden >= px(1.) {
                window.paint_quad(fill(bounds, color));
            }
        },
    );
    let line = line.absolute().left_0().right_0().h(px(1.));
    if edge == Edge::Top { line.top_0() } else { line.bottom_0() }
}
