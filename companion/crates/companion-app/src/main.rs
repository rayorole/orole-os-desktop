//! Companion, the desktop app.
#![windows_subsystem = "windows"]

use std::{env, path::PathBuf, rc::Rc};

use companion_app::{
    app::App,
    instance::{self, Claim},
    platform::{self, Windows},
    shell,
    tray::{Tray, TrayEvent},
    ui,
};
use companion_client::{Client, Config};

/// The daemon beside the app, or the one `COMPANION_DAEMON` names while developing.
fn daemon_exe() -> Option<PathBuf> {
    let beside = env::current_exe().ok()?.with_file_name("orole-daemon.exe");
    if beside.is_file() { None } else { env::var_os("COMPANION_DAEMON").map(PathBuf::from) }
}

/// The body of the mark in the light theme, which the tray shows in both.
fn brand() -> [u8; 3] {
    let brand = companion_theme::Theme::default().light.brand;
    [brand.r, brand.g, brand.b].map(|part| (part.clamp(0., 1.) * 255.).round() as u8)
}

fn main() -> std::io::Result<()> {
    let data_dir = companion_client::data_dir()?;
    let first = match instance::claim(&data_dir)? {
        Claim::First(first) => first,
        Claim::Second => return Ok(()),
    };
    let (shown, reachable) = (first.shown.clone(), first.reachable);
    let config = Config {
        data_dir: data_dir.clone(),
        daemon_exe: daemon_exe(),
        app_version: env!("CARGO_PKG_VERSION").into(),
    };
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        ui::init(cx);
        shell::init(cx);
        // Only on the desktop the owner sees: Explorer is there, and nothing else should get an icon.
        let added = platform::on_default_desktop().then(|| Tray::add(brand())).flatten();
        let (tray, clicked) = added.unzip();
        platform::set_desktop(Rc::new(Windows::new(data_dir, tray)), cx);
        let (client, events) = Client::start(config);
        let app = App::install(client, events, cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let opened = shell::open(app, cx);
        cx.spawn(async move |cx| {
            if opened.await.is_err() {
                cx.update(|cx| cx.quit());
            } else if !reachable {
                let said = "Another program took the name Companion listens on. Starting Companion again will not bring this window back.";
                cx.update(|cx| ui::Toast::problem(said).show(cx));
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            while shown.recv().await.is_ok() {
                cx.update(shell::bring_back);
            }
        })
        .detach();
        if let Some(clicked) = clicked {
            cx.spawn(async move |cx| {
                while let Ok(event) = clicked.recv().await {
                    match event {
                        TrayEvent::Open => cx.update(shell::bring_back),
                        TrayEvent::Quit => cx.update(|cx| cx.quit()),
                    }
                }
            })
            .detach();
        }
    });
    // Held until the app ends, so that a second start finds this one.
    drop(first);
    Ok(())
}
