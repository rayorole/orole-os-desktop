use std::sync::LazyLock;

use crate::{Theme, Tokens, parse};

const COMPANION: &str = include_str!("../themes/companion.css");

/// The ready themes: name and CSS.
pub fn ready() -> [(&'static str, &'static str); 4] {
    [
        ("Companion", COMPANION),
        ("Cobalt", include_str!("../themes/cobalt.css")),
        ("Moss", include_str!("../themes/moss.css")),
        ("Plum", include_str!("../themes/plum.css")),
    ]
}

static DEFAULT: LazyLock<Theme> = LazyLock::new(|| {
    let blank = Theme {
        light: Tokens::default(),
        dark: Tokens::default(),
        radius: 0.0,
        font_sans: String::new(),
        font_mono: String::new(),
    };
    parse::read(COMPANION, blank).theme
});

impl Default for Theme {
    fn default() -> Self {
        DEFAULT.clone()
    }
}
