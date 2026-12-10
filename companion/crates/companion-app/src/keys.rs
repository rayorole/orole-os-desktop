//! The keys of the whole window. Enter, Shift+Enter and Ctrl+Enter belong to the message box.

use companion_state::Tab;
use gpui_kit::{App as Cx, KeyBinding, actions};

use crate::{
    app::{App, Page, Route, Start},
    search,
};

actions!(companion, [Back, NewThing, OpenSettings, Quit, ResetTheme, Search, ToggleSidebar]);

/// Call once, after `ui::init`.
pub fn init(cx: &mut Cx) {
    // Not on the window's view: that gets no keys while nothing has the focus.
    cx.on_action(|_: &Back, cx| App::get(cx).update(cx, App::back));
    cx.on_action(|_: &NewThing, cx| App::get(cx).update(cx, |app, cx| app.go_home(Start::Bot, cx)));
    cx.on_action(|_: &OpenSettings, cx| {
        App::get(cx).update(cx, |app, cx| app.go(Route::Page(Page::Settings(Tab::General)), cx));
    });
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &ResetTheme, cx| App::get(cx).update(cx, App::reset_theme));
    cx.on_action(|_: &ToggleSidebar, cx| {
        App::get(cx).update(cx, |app, cx| {
            let hidden = !app.ui().sidebar_hidden;
            app.change_ui(move |ui| ui.sidebar_hidden = hidden, cx);
        });
    });
    cx.on_action(|_: &Search, cx| search::open(cx));
    cx.bind_keys([
        KeyBinding::new("alt-left", Back, None),
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
        KeyBinding::new("ctrl-k", Search, None),
        KeyBinding::new("ctrl-n", NewThing, None),
        KeyBinding::new("ctrl-,", OpenSettings, None),
        // Without the tray, Close only minimises.
        KeyBinding::new("ctrl-q", Quit, None),
    ]);
    // By the place of the key: on a Belgian keyboard the 0 itself already needs Shift.
    let reset = KeyBinding::load("ctrl-shift-0", Box::new(ResetTheme), None, true, None, cx);
    cx.bind_keys(reset);
}
