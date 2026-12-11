//! The companion itself, from `docs/superpowers/specs/companion-logo.svg`.

use gpui_kit::{App, IntoElement, ParentElement, Pixels, RenderOnce, Styled, Window, div, svg};

use super::theme;

// A little over the outline of the body, so that its edge is not cut.
const BODY: &str = concat!(
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="222 216 580 586"><path fill="#000" d="M464 227H560C718 227 "##,
    r##"790 295 790 453V564C790 721 721 790 560 790H464C305 790 234 721 234 564V453C234 295 305 227 464 227Z"/></svg>"##,
);
const EYES: &str = concat!(
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="222 216 580 586"><g fill="#000">"##,
    r##"<ellipse cx="455.5" cy="474.5" rx="46" ry="72" transform="rotate(-5 455.5 474.5)"/>"##,
    r##"<ellipse cx="642.5" cy="436.5" rx="46" ry="72" transform="rotate(-5 642.5 436.5)"/></g></svg>"##,
);

#[derive(IntoElement)]
pub struct Logo(pub Pixels);

impl RenderOnce for Logo {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let layer = |shape: &str| svg().absolute().inset_0().size_full().data(shape.as_bytes());
        div()
            .relative()
            .flex_none()
            .size(self.0)
            .child(layer(BODY).text_color(theme(cx).brand))
            .child(layer(EYES).text_color(gpui_kit::white()))
    }
}
