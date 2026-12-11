//! The keys of the list, and the row they are at.

use companion_state::Target;
use gpui_kit::{Bounds, Context, KeyDownEvent, Pixels, Window, point, px, size};

use super::{
    Sidebar,
    lines::{Lines, Spot},
};
use crate::{app::Route, ui::ROW_HEIGHT};

/// What stays free around a row that is brought into view.
const ROOM: f32 = 8.;

impl Sidebar {
    pub(super) fn open(&mut self, spot: &Spot, cx: &mut Context<Self>) {
        self.at = Some(spot.clone());
        let route = match spot {
            Spot::Row(Target::Bot(id)) => Route::Bot(id.clone()),
            Spot::Row(Target::Task(id)) => Route::Task(id.clone()),
            Spot::Older => {
                self.older = !self.older;
                return self.arrange(false, cx);
            }
        };
        self.app.update(cx, |app, cx| app.go(route, cx));
    }

    /// Where the keys are: at first the row that is open, or the first one.
    pub(super) fn place(&self, spots: &[Spot], cx: &gpui_kit::App) -> Option<usize> {
        let find = |spot: &Spot| spots.iter().position(|other| other == spot);
        let open = || self.app.read(cx).target().and_then(|target| find(&Spot::Row(target)));
        self.at.as_ref().and_then(find).or_else(open).or((!spots.is_empty()).then_some(0))
    }

    /// When the row under the keys is gone, they go to the one that takes its place.
    pub(super) fn keep_place(&mut self, before: &Lines) {
        let Some(at) = self.at.take() else { return };
        let spots = self.lines.spots();
        let was = || before.spots().iter().position(|spot| *spot == at);
        self.at = if spots.contains(&at) {
            Some(at)
        } else {
            was().and_then(|was| spots.get(was).or(spots.last())).cloned()
        };
    }

    pub(super) fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Not for a button or a text field in the list.
        if !self.focus.is_focused(window) {
            return;
        }
        let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        let menu = key == "menu" || key == "f10" && held.shift;
        if held.modified() && !menu {
            return;
        }
        let spots = self.lines.spots();
        let at = self.place(&spots, cx);
        let target = at.and_then(|at| match &spots[at] {
            Spot::Row(target) => Some(target.clone()),
            Spot::Older => None,
        });
        match (key, at, target) {
            ("up", None | Some(0), _) => window.focus_prev(cx),
            ("up", Some(at), _) => self.move_to(&spots, at - 1, cx),
            ("down", Some(at), _) => self.move_to(&spots, at + 1, cx),
            ("home", Some(_), _) => self.move_to(&spots, 0, cx),
            ("end", Some(_), _) => self.move_to(&spots, spots.len(), cx),
            ("enter" | "space", Some(at), _) => self.open(&spots[at], cx),
            ("f2", _, Some(target)) => self.start_rename(&target, window, cx),
            ("delete", _, Some(target)) => self.ask_to_remove(&target, window, cx),
            (_, _, Some(target)) if menu => self.open_menu(&target, self.bounds_of(&target), window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn move_to(&mut self, spots: &[Spot], to: usize, cx: &mut Context<Self>) {
        let to = to.min(spots.len() - 1);
        self.at = Some(spots[to].clone());
        if to == 0 {
            // With the head above it.
            self.scroll.set_offset(point(px(0.), px(0.)));
        } else {
            self.reveal(&spots[to]);
        }
        cx.notify();
    }

    /// Scrolls no further than needed.
    pub(super) fn reveal(&self, spot: &Spot) {
        let Some(top) = self.lines.top_of(spot) else { return };
        let (view, from) = (f32::from(self.scroll.bounds().size.height), -f32::from(self.scroll.offset().y));
        let lowest = top + f32::from(ROW_HEIGHT) + ROOM - view;
        let to = if top - ROOM < from { top - ROOM } else { from.max(lowest) };
        if view > 0. && to != from {
            self.scroll.set_offset(point(px(0.), px(-to.max(0.))));
        }
    }

    /// Where the row is in the window.
    pub(super) fn bounds_of(&self, target: &Target) -> Bounds<Pixels> {
        let view = self.scroll.bounds();
        let top = self.lines.top_of(&Spot::Row(target.clone())).unwrap_or_default();
        let corner = view.origin + point(px(8.), self.scroll.offset().y + px(top));
        Bounds::new(corner, size(view.size.width - px(16.), ROW_HEIGHT))
    }
}
