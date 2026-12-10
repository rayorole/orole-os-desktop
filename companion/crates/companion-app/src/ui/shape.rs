//! Every bot has a small shape, made from its id, so that it looks the same everywhere and needs no picture.

use companion_protocol::chat::Bot;
use gpui_kit::{App, Hsla, IntoElement, Pixels, RenderOnce, Rgba, Styled, Window, rgb, svg};

const SHAPES: [&str; 4] = [
    r##"<circle cx="8" cy="8" r="7"/>"##,
    r##"<path d="M1 11.5a7 7 0 0114 0z"/>"##,
    r##"<path d="M2 14V2a12 12 0 0112 12z"/>"##,
    r##"<path d="M8 1.8L15 14H1z"/>"##,
];

/// These say who it is, not what state it is in, so they are the same in every theme.
const COLORS: [u32; 6] = [0xe0517f, 0xe0692b, 0x1c9a78, 0x9a63dc, 0x2a8fbd, 0x7f8f2c];

#[derive(IntoElement)]
pub struct BotShape {
    shape: usize,
    color: Hsla,
    size: Pixels,
}

impl BotShape {
    pub fn new(bot: &Bot, size: Pixels) -> Self {
        Self::of(&bot.id, &bot.color, size)
    }

    /// `color` is what the owner chose, as `#rrggbb`; anything else leaves the choice to the id.
    pub fn of(id: &str, color: &str, size: Pixels) -> Self {
        let (shape, own) = looks(id);
        let color = Rgba::try_from(color).map_or_else(|_| rgb(COLORS[own]).into(), Hsla::from);
        Self { shape, color, size }
    }
}

/// FNV-1a: the same on every computer and in every version.
fn looks(id: &str) -> (usize, usize) {
    let hash = id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    let pick = |part: u64, count: usize| (part % count as u64) as usize;
    (pick(hash >> 8, SHAPES.len()), pick(hash >> 32, COLORS.len()))
}

impl RenderOnce for BotShape {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let shape = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16">{}</svg>"##,
            SHAPES[self.shape]
        );
        svg().flex_none().size(self.size).data(shape.as_bytes()).text_color(self.color)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use companion_theme::{Rgba, Theme, contrast};

    use super::*;

    #[test]
    fn an_id_always_gives_the_same_looks() {
        assert_eq!(looks("bot-1"), looks("bot-1"));
        let all: HashSet<_> = (0..400).map(|i| looks(&format!("bot-{i}"))).collect();
        assert_eq!(all.len(), SHAPES.len() * COLORS.len(), "every shape in every colour is used");
    }

    #[test]
    fn the_chosen_color_wins_and_a_broken_one_does_not() {
        let color = |text| BotShape::of("b", text, gpui_kit::px(14.)).color;
        assert_eq!(color("#112233"), Hsla::from(rgb(0x112233)));
        assert_eq!(color(""), color("nonsense"));
    }

    #[test]
    fn every_color_shows_in_light_and_dark() {
        let theme = Theme::default();
        for hex in COLORS {
            let part = |shift: u32| (hex >> shift & 0xff) as f32 / 255.;
            let color = Rgba { r: part(16), g: part(8), b: part(0), a: 1. };
            for surface in [theme.light.sidebar, theme.dark.sidebar] {
                assert!(contrast(color, surface) >= 3., "{hex:06x} on {surface:?}");
            }
        }
    }
}
