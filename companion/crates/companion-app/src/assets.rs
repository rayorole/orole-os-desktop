//! What is built into the program: the two fonts.

use std::borrow::Cow;

use gpui_kit::{App, Result, SharedString};

pub const SANS: &str = "Host Grotesk";
pub const MONO: &str = "IBM Plex Mono";

const FONTS: [&[u8]; 5] = [
    include_bytes!("../assets/fonts/HostGrotesk-Regular.ttf"),
    include_bytes!("../assets/fonts/HostGrotesk-Medium.ttf"),
    include_bytes!("../assets/fonts/HostGrotesk-SemiBold.ttf"),
    include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf"),
    include_bytes!("../assets/fonts/IBMPlexMono-Medium.ttf"),
];

pub fn load_fonts(cx: &App) -> Result<()> {
    cx.text_system().add_fonts(FONTS.map(Cow::Borrowed).into())
}

/// The font a theme names, or `own` when it is not installed.
pub fn font_or(name: &str, own: &'static str, cx: &App) -> SharedString {
    let known = name == own || cx.text_system().all_font_names().iter().any(|font| font == name);
    if known { name.to_owned().into() } else { own.into() }
}
