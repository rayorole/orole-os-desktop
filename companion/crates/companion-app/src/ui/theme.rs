//! The theme's tokens as GPUI colours, with every tint the screens use mixed once.

use std::sync::Arc;

use companion_theme::{Rgba, Theme, Tokens, mix};
use gpui_kit::{
    App, BoxShadow, Global, Hsla, Pixels, SharedString, WindowAppearance, component, hsla, point, px,
};

use crate::assets;

pub struct UiTheme {
    pub dark: bool,

    pub background: Hsla,
    pub foreground: Hsla,
    pub sidebar: Hsla,
    pub card: Hsla,
    pub popover: Hsla,
    pub accent: Hsla,
    /// Quiet text: `--muted-foreground`.
    pub muted: Hsla,
    pub border: Hsla,
    pub input: Hsla,
    pub primary: Hsla,
    pub primary_foreground: Hsla,
    pub brand: Hsla,
    pub attention: Hsla,
    pub success: Hsla,
    pub destructive: Hsla,

    /// Section names and placeholders.
    pub faint: Hsla,
    /// The selected row, on the sidebar.
    pub selected: Hsla,
    pub row_hover: Hsla,
    /// The item of a menu that Enter or a click would choose.
    pub menu_hover: Hsla,
    pub focus: Hsla,
    pub primary_hover: Hsla,
    pub destructive_hover: Hsla,
    /// The border of a field that is being typed in.
    pub typing: Hsla,
    pub warn_text: Hsla,
    pub warn_fill: Hsla,
    pub warn_line: Hsla,
    pub added: Hsla,
    pub removed: Hsla,
    /// The large message box, which lies over the Home scene.
    pub glass: Hsla,
    pub glass_line: Hsla,
    pub glass_typing: Hsla,
    /// Over the app while a dialog is open.
    pub veil: Hsla,

    /// Rows and fields.
    pub radius_small: Pixels,
    pub radius: Pixels,
    /// Menus and dialogs.
    pub radius_large: Pixels,
    /// The message box.
    pub radius_box: Pixels,

    pub sans: SharedString,
    pub mono: SharedString,
    /// Only for what floats.
    pub shadow: Arc<[BoxShadow]>,
    /// Under the large message box.
    pub glass_shadow: BoxShadow,
}

impl Global for UiTheme {}

/// Which of a theme's two modes is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// The same as Windows, also when that changes.
    #[default]
    Windows,
    Light,
    Dark,
}

impl Mode {
    pub fn is_dark(self, windows: WindowAppearance) -> bool {
        match self {
            Self::Windows => matches!(windows, WindowAppearance::Dark | WindowAppearance::VibrantDark),
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

pub fn theme(cx: &App) -> &UiTheme {
    cx.global::<UiTheme>()
}

/// Shows this theme from the next frame on, in our controls and in the kit's text fields and scrollbars.
pub fn set_theme(theme: &Theme, dark: bool, cx: &mut App) {
    let sans = assets::font_or(&theme.font_sans, assets::SANS, cx);
    let mono = assets::font_or(&theme.font_mono, assets::MONO, cx);
    let ui = UiTheme::new(theme, dark, sans, mono);
    set_kit_theme(&ui, cx);
    cx.set_global(ui);
    cx.refresh_windows();
}

fn color(Rgba { r, g, b, a }: Rgba) -> Hsla {
    gpui_kit::Rgba { r, g, b, a }.into()
}

impl UiTheme {
    fn new(theme: &Theme, dark: bool, sans: SharedString, mono: SharedString) -> Self {
        let t: &Tokens = if dark { &theme.dark } else { &theme.light };
        // As CSS: `color-mix(in srgb, <top> <share>, <under>)`.
        let on = |under, top, share| color(mix(under, top, share));
        let selected = on(t.sidebar, t.foreground, 0.09);
        let depth = if dark { (18., 44., 0.5) } else { (12., 34., 0.16) };
        Self {
            dark,
            background: color(t.background),
            foreground: color(t.foreground),
            sidebar: color(t.sidebar),
            card: color(t.card),
            popover: color(t.popover),
            accent: color(t.accent),
            muted: color(t.muted_foreground),
            border: color(t.border),
            input: color(t.input),
            primary: color(t.primary),
            primary_foreground: color(t.primary_foreground),
            brand: color(t.brand),
            attention: color(t.attention),
            success: color(t.success),
            destructive: color(t.destructive),
            faint: on(t.background, t.muted_foreground, 0.92),
            selected,
            row_hover: selected.opacity(0.55),
            menu_hover: on(t.popover, t.foreground, if dark { 0.09 } else { 0.06 }),
            focus: color(t.brand).opacity(0.6),
            primary_hover: on(t.background, t.primary, 0.86),
            destructive_hover: on(t.background, t.destructive, 0.86),
            typing: on(t.background, t.foreground, 0.42),
            warn_text: on(t.foreground, t.attention, 0.62),
            warn_fill: on(t.background, t.attention, 0.09),
            warn_line: on(t.background, t.attention, 0.38),
            added: on(t.background, t.success, 0.14),
            removed: on(t.background, t.destructive, 0.14),
            glass: color(t.card).opacity(0.46),
            glass_line: color(t.foreground).opacity(0.22),
            glass_typing: color(t.foreground).opacity(0.46),
            veil: hsla(0., 0., 0., 0.38),
            radius_small: px(theme.radius * 0.6),
            radius: px(theme.radius),
            radius_large: px(theme.radius * 1.4),
            radius_box: px(theme.radius * 2.4),
            sans,
            mono,
            shadow: Arc::new([BoxShadow {
                color: hsla(0., 0., 0., depth.2),
                offset: point(px(0.), px(depth.0)),
                blur_radius: px(depth.1 / 2.),
                spread_radius: px(0.),
                inset: false,
            }]),
            glass_shadow: BoxShadow {
                color: hsla(0., 0., 0., 0.14),
                offset: point(px(0.), px(18.)),
                blur_radius: px(25.),
                spread_radius: px(0.),
                inset: false,
            },
        }
    }
}

/// Windows stops the caret blinking this long after the last key (CaretTimeout), and so does the app.
const CARET_REST: std::time::Duration = std::time::Duration::from_secs(5);

fn set_kit_theme(ui: &UiTheme, cx: &mut App) {
    use component::{Theme, ThemeMode, input::CursorBlink, scroll::ScrollbarMode};
    // The mode loads the kit's own colours, so ours go over them in a second step.
    Theme::change(if ui.dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    Theme::update(cx, |kit| {
        kit.font_family = ui.sans.clone();
        kit.font_size = px(14.);
        kit.mono_font_family = ui.mono.clone();
        kit.mono_font_size = px(12.5);
        kit.radius = ui.radius_small;
        kit.radius_lg = ui.radius_large;
        kit.scrollbar_mode = ScrollbarMode::Scrolling;
        kit.background = ui.background;
        kit.foreground = ui.foreground;
        kit.border = ui.border;
        kit.input = ui.input;
        kit.ring = ui.focus;
        kit.caret = ui.foreground;
        kit.cursor_blink = CursorBlink::default().with_idle_timeout(CARET_REST);
        kit.selection = ui.brand.opacity(0.28);
        kit.muted = ui.accent;
        kit.muted_foreground = ui.faint;
        kit.accent = ui.accent;
        kit.accent_foreground = ui.foreground;
        kit.primary = ui.primary;
        kit.primary_hover = ui.primary_hover;
        kit.primary_active = ui.primary_hover;
        kit.primary_foreground = ui.primary_foreground;
        kit.secondary = ui.accent;
        kit.secondary_foreground = ui.foreground;
        kit.popover = ui.popover;
        kit.popover_foreground = ui.foreground;
        kit.link = ui.brand;
        kit.link_hover = ui.brand;
        kit.link_active = ui.brand;
        kit.danger = ui.destructive;
        kit.success = ui.success;
        kit.warning = ui.attention;
        kit.scrollbar = ui.background.opacity(0.);
        kit.scrollbar_thumb = ui.input;
        kit.scrollbar_thumb_hover = ui.typing;
    });
}

#[cfg(test)]
mod tests {
    use companion_theme::contrast;

    use super::*;

    #[test]
    fn mixed_text_can_be_read_in_every_ready_theme() {
        let back = |color: Hsla| {
            let gpui_kit::Rgba { r, g, b, a } = color.into();
            Rgba { r, g, b, a }
        };
        for (name, css) in companion_theme::ready() {
            for dark in [false, true] {
                let ui = UiTheme::new(&companion_theme::parse(css).theme, dark, "".into(), "".into());
                let pairs = [
                    ("faint on sidebar", ui.faint, ui.sidebar),
                    ("faint on background", ui.faint, ui.background),
                    ("faint on card", ui.faint, ui.card),
                    ("warning", ui.warn_text, ui.warn_fill),
                ];
                for (what, text, surface) in pairs {
                    let ratio = contrast(back(text), back(surface));
                    assert!(ratio >= 4.5, "{what} has {ratio:.2} in {name}, dark: {dark}");
                }
            }
        }
    }
}
