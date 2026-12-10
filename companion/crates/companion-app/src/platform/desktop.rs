//! What the app asks of Windows outside its window. Tests put their own in its place, so nothing real opens.

use std::rc::Rc;

use gpui_kit::{App, Global, Window};

pub trait Desktop: 'static {
    /// Opens the folder with the service's logs in Explorer.
    fn open_logs(&self);
    /// Whether the icon is in the notification area now.
    fn tray_shown(&self) -> bool;
    fn hide(&self, window: &Window);
    fn minimise(&self, window: &Window);
    /// Out of the tray, out of the taskbar, and in front where Windows allows it.
    fn show(&self, window: &Window);
    /// Ends the app and its window. The service keeps running.
    fn quit(&self, cx: &App);
}

/// Until one is set: nothing happens, and there is no tray.
struct Nothing;

impl Desktop for Nothing {
    fn open_logs(&self) {}
    fn tray_shown(&self) -> bool {
        false
    }
    fn hide(&self, _: &Window) {}
    fn minimise(&self, _: &Window) {}
    fn show(&self, _: &Window) {}
    fn quit(&self, _: &App) {}
}

struct TheDesktop(Rc<dyn Desktop>);

impl Global for TheDesktop {}

pub fn set_desktop(desktop: Rc<dyn Desktop>, cx: &mut App) {
    cx.set_global(TheDesktop(desktop));
}

pub fn desktop(cx: &App) -> Rc<dyn Desktop> {
    cx.try_global::<TheDesktop>().map_or_else(|| Rc::new(Nothing) as Rc<dyn Desktop>, |it| it.0.clone())
}
