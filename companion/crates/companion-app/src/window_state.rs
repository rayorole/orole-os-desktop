//! The size and place of the window, kept in `companion.ui` and used again at the next start.

use gpui_kit::{Bounds, Pixels, WindowBounds, point, px, size};
use serde::{Deserialize, Serialize};

use crate::title_bar::HEIGHT;

/// The smallest window that still has room for a page beside the widest sidebar.
pub const SMALLEST: (f32, f32) = (960., 600.);
/// So much of the top of the window must be on one screen to be able to move it.
const GRIP: f32 = 100.;

/// In the pixels of GPUI, as Windows places it when it is not maximised.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub maximized: bool,
}

impl Place {
    /// `None` for full screen, which is not kept.
    pub fn of(bounds: WindowBounds) -> Option<Self> {
        let (place, maximized) = match bounds {
            WindowBounds::Windowed(place) => (place, false),
            WindowBounds::Maximized(place) => (place, true),
            WindowBounds::Fullscreen(_) => return None,
        };
        let [x, y, width, height] =
            [place.origin.x, place.origin.y, place.size.width, place.size.height].map(f32::from);
        [x, y, width, height].iter().all(|number| number.is_finite()).then_some(Self {
            x,
            y,
            width,
            height,
            maximized,
        })
    }

    /// Where to open the window on these screens, or `None` when its top is not on one of them any more.
    pub fn on(&self, screens: &[Bounds<Pixels>]) -> Option<WindowBounds> {
        let width = self.width.max(SMALLEST.0);
        let height = self.height.max(SMALLEST.1);
        let top = Bounds::new(point(px(self.x), px(self.y)), size(px(width), HEIGHT));
        let reachable = screens.iter().any(|screen| {
            let shared = screen.intersect(&top);
            f32::from(shared.size.width) >= GRIP && shared.size.height >= HEIGHT / 2.
        });
        let place = Bounds::new(point(px(self.x), px(self.y)), size(px(width), px(height)));
        reachable.then_some(if self.maximized {
            WindowBounds::Maximized(place)
        } else {
            WindowBounds::Windowed(place)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    fn place(x: f32, y: f32) -> Place {
        Place { x, y, width: 1200., height: 760., maximized: false }
    }

    #[test]
    fn a_place_on_a_screen_that_is_gone_is_not_used() {
        let both = [screen(0., 0., 1920., 1080.), screen(1920., 0., 2560., 1440.)];
        let on_second = place(2400., 200.);
        assert!(on_second.on(&both).is_some());
        assert_eq!(on_second.on(&both[..1]), None, "the second screen was taken away");
    }

    #[test]
    fn the_top_of_the_window_must_be_reachable() {
        let screens = [screen(0., 0., 1920., 1080.)];
        assert!(place(100., 100.).on(&screens).is_some());
        assert!(place(-1150., 100.).on(&screens).is_none(), "only 50 px are on the screen");
        assert!(place(-1000., 100.).on(&screens).is_some(), "200 px are on the screen");
        assert!(place(100., 1070.).on(&screens).is_none(), "the title bar is below the screen");
        assert!(place(100., -300.).on(&screens).is_none(), "the title bar is above the screen");
        assert!(place(5000., 5000.).on(&screens).is_none());
    }

    #[test]
    fn maximised_comes_back_with_its_smaller_place() {
        let screens = [screen(0., 0., 1920., 1080.)];
        let kept = Place { maximized: true, ..place(100., 80.) };
        let bounds = Bounds::new(point(px(100.), px(80.)), size(px(1200.), px(760.)));
        assert_eq!(kept.on(&screens), Some(WindowBounds::Maximized(bounds)));
        assert_eq!(Place::of(WindowBounds::Maximized(bounds)), Some(kept));
        assert_eq!(Place::of(WindowBounds::Fullscreen(bounds)), None);
    }

    #[test]
    fn a_window_is_never_smaller_than_the_smallest() {
        let screens = [screen(0., 0., 1920., 1080.)];
        let tiny = Place { width: 300., height: 200., ..place(10., 10.) };
        let Some(WindowBounds::Windowed(bounds)) = tiny.on(&screens) else { panic!("not restored") };
        assert_eq!((f32::from(bounds.size.width), f32::from(bounds.size.height)), SMALLEST);
    }
}
