use crate::{Rgba, Theme, color::over};

const READABLE: f32 = 4.5;

/// WCAG contrast, 1 to 21, of text `a` on surface `b`.
pub fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (a, b) = (luminance(over(a, b)), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn luminance(c: Rgba) -> f32 {
    let linear = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
}

pub(crate) struct Unreadable {
    pub dark: bool,
    pub text: &'static str,
    pub surface: &'static str,
    pub what: &'static str,
}

/// Each text with its worst surface.
pub(crate) fn unreadable(theme: &Theme) -> Vec<Unreadable> {
    let mut found = Vec::new();
    for (dark, t) in [(false, &theme.light), (true, &theme.dark)] {
        let surfaces = [
            ("background", t.background),
            ("sidebar", t.sidebar),
            ("card", t.card),
            ("popover", t.popover),
            ("accent", t.accent),
        ];
        // Without accent: there the quiet text of shadcn/ui itself is just too weak.
        let main = &surfaces[..4];
        let checks = [
            ("text", "foreground", t.foreground, &surfaces[..]),
            ("quiet text", "muted-foreground", t.muted_foreground, main),
            ("the colour for added and done", "success", t.success, main),
            ("the colour for removed and failed", "destructive", t.destructive, main),
            ("button text", "primary-foreground", t.primary_foreground, &[("primary", t.primary)][..]),
        ];
        for (what, text, color, surfaces) in checks {
            let worst = surfaces
                .iter()
                .map(|(name, surface)| (*name, contrast(color, *surface)))
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((surface, ratio)) = worst
                && ratio < READABLE
            {
                found.push(Unreadable { dark, text, surface, what });
            }
        }
    }
    found
}
