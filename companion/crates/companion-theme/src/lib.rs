//! Reads themes written as CSS tokens. Never loads or runs anything.

mod color;
mod contrast;
mod parse;
mod ready;

pub use color::{Rgba, mix};
pub use contrast::contrast;
pub use parse::{Kind, Parsed, Problem, parse, set_token};
pub use ready::ready;

macro_rules! tokens {
    ($($field:ident $name:literal,)*) => {
        /// The colours of one mode, named as in the CSS.
        #[derive(Clone, Copy, Debug, Default, PartialEq)]
        pub struct Tokens {
            $(pub $field: Rgba,)*
        }

        impl Tokens {
            fn get_mut(&mut self, name: &str) -> Option<&mut Rgba> {
                match name {
                    $($name => Some(&mut self.$field),)*
                    _ => None,
                }
            }
        }
    };
}

tokens! {
    background "background",
    foreground "foreground",
    sidebar "sidebar",
    card "card",
    popover "popover",
    accent "accent",
    muted_foreground "muted-foreground",
    border "border",
    input "input",
    primary "primary",
    primary_foreground "primary-foreground",
    brand "brand",
    attention "attention",
    success "success",
    destructive "destructive",
}

/// `Theme::default()` is the Companion theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub light: Tokens,
    pub dark: Tokens,
    /// Corner size in pixels, 0 to 20.
    pub radius: f32,
    /// One family name. It may not be installed.
    pub font_sans: String,
    pub font_mono: String,
}
