//! The shadow of a box that can be seen through. GPUI would draw it behind the whole box.

use gpui_kit::{App, Bounds, ContentMask, Corners, Pixels, Window, bounds, point, px, size};

use crate::ui::theme;

/// In steps of this, the shadow follows the round corners.
const STEP: f32 = 2.;
const REACH: f32 = 90.;

/// How far the edge is from the side, this far below the top of a round corner.
fn inset(below: f32, radius: f32) -> f32 {
    radius - (radius * radius - (radius - below).powi(2)).max(0.).sqrt()
}

/// Draw this behind the box.
pub fn shadow(area: Bounds<Pixels>, radius: Pixels, window: &mut Window, cx: &App) {
    let shadow = std::slice::from_ref(&theme(cx).glass_shadow);
    let radius = radius.min(area.size.height / 2.);
    let (wide, high, reach) = (area.size.width, area.size.height, px(REACH));
    let mut part = |x: Pixels, y: Pixels, width: Pixels, height: Pixels| {
        let bounds = bounds(area.origin + point(x, y), size(width, height));
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            window.paint_drop_shadows(area, Corners::all(radius), shadow);
        });
    };
    let all = wide + reach * 2.;
    part(-reach, -reach, all, reach);
    part(-reach, high, all, reach);
    part(-reach, radius, reach, high - radius * 2.);
    part(wide, radius, reach, high - radius * 2.);
    let round = f32::from(radius);
    for step in 0..(round / STEP).ceil() as usize {
        let from = step as f32 * STEP;
        let tall = STEP.min(round - from);
        let width = reach + px(inset(from + tall / 2., round));
        for y in [px(from), high - px(from + tall)] {
            part(-reach, y, width, px(tall));
            part(wide + reach - width, y, width, px(tall));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_inset_follows_a_round_corner() {
        assert_eq!(inset(0., 24.), 24.);
        assert_eq!(inset(24., 24.), 0.);
        assert!((inset(7.03, 24.) - 7.03).abs() < 0.01, "halfway round it is as far from both sides");
    }
}
