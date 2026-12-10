//! The window around everything.

use std::time::Duration;

use companion_app::{
    app::{App, Route, UiSettings},
    shell::{self, Shell},
    ui::{self, theme},
};
use companion_client::Fake;
use companion_protocol::settings;
use gpui_kit::{
    AppContext, Entity, TestAppContext, VisualTestContext, WindowAppearance, base,
    test::{TestQueryExt, TestWindowExt},
};
use serde_json::{Value, json};

fn open(ui: Value, cx: &mut TestAppContext) -> (Entity<App>, &mut VisualTestContext) {
    let (fake, events) = Fake::start();
    fake.on::<settings::List>(move |_| Ok(json!({ "companion.ui": ui })));
    let app = cx.update(|cx| {
        gpui_kit::init(cx);
        ui::init(cx);
        shell::init(cx);
        App::install(fake, events, cx)
    });
    let shown = app.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let shell = cx.new(|cx| Shell::new(shown, window, cx));
        base::Root::new(shell, window, cx)
    });
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
    (app, cx)
}

fn press(cx: &mut VisualTestContext, key: &str) {
    cx.update(|window, cx| window.press(key, cx));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn alt_and_left_go_back(cx: &mut TestAppContext) {
    let (app, cx) = open(json!({}), cx);
    app.update(cx, |app, cx| {
        app.go(Route::Bot("b1".into()), cx);
        app.go(Route::NewBot, cx);
    });
    press(cx, "alt-left");
    assert_eq!(app.read_with(cx, |app, _| app.route().clone()), Route::Bot("b1".into()));
    press(cx, "alt-left");
    press(cx, "alt-left");
    assert_eq!(app.read_with(cx, |app, _| app.route().clone()), Route::Home);
}

#[gpui_kit::test]
fn the_mode_is_that_of_windows_unless_one_is_chosen(cx: &mut TestAppContext) {
    let (app, cx) = open(json!({}), cx);
    assert!(!cx.update(|_, cx| theme(cx).dark), "Windows is light in tests");
    let ui = |mode: &str| UiSettings::read(Some(&json!({ "mode": mode })));
    app.update(cx, |app, cx| app.change_ui(move |now| *now = ui("dark"), cx));
    assert!(cx.update(|_, cx| theme(cx).dark));
    assert!(ui("windows").mode().is_dark(WindowAppearance::Dark));
    assert!(!ui("light").mode().is_dark(WindowAppearance::Dark));
    assert!(ui("something new").mode().is_dark(WindowAppearance::Dark), "as Windows when it cannot be read");
}

#[gpui_kit::test]
fn the_theme_can_always_be_reset(cx: &mut TestAppContext) {
    let (app, cx) = open(json!({ "theme": "Moss", "mode": "dark" }), cx);
    let moss = cx.update(|_, cx| theme(cx).brand);
    press(cx, "ctrl-shift-0");
    let (brand, dark) = cx.update(|_, cx| (theme(cx).brand, theme(cx).dark));
    assert!(brand != moss && dark);
    assert_eq!(app.read_with(cx, |app, _| app.ui().theme.clone()), "Companion");
}

#[gpui_kit::test]
fn the_window_buttons_have_names(cx: &mut TestAppContext) {
    let (_, cx) = open(json!({}), cx);
    cx.update(|window, _| {
        for name in ["Minimise", "Maximise", "Close"] {
            window.find_by_label(name);
        }
    });
}
