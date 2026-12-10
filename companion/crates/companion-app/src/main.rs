//! Companion, the desktop app.
#![windows_subsystem = "windows"]

use std::{env, path::PathBuf};

use companion_app::{app::App, shell, ui};
use companion_client::{Client, Config};

/// The daemon beside the app, or the one `COMPANION_DAEMON` names while developing.
fn daemon_exe() -> Option<PathBuf> {
    let beside = env::current_exe().ok()?.with_file_name("orole-daemon.exe");
    if beside.is_file() { None } else { env::var_os("COMPANION_DAEMON").map(PathBuf::from) }
}

fn main() -> std::io::Result<()> {
    let config = Config {
        data_dir: companion_client::data_dir()?,
        daemon_exe: daemon_exe(),
        app_version: env!("CARGO_PKG_VERSION").into(),
    };
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        ui::init(cx);
        shell::init(cx);
        let (client, events) = Client::start(config);
        let app = App::install(client, events, cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let opened = shell::open(app, cx);
        cx.spawn(async move |cx| {
            if opened.await.is_err() {
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
    Ok(())
}
