//! Fills an empty data folder with bots and projects, through the service, for pictures of the real app:
//! `OROLE_HOME=<a temporary folder> COMPANION_DAEMON=<orole-daemon.exe> cargo run -p companion-app --example seed`.
//! It starts no task and sends no message, so no model runs.

use std::{env, error::Error, fs, io::ErrorKind, path::PathBuf};

use companion_client::{Client, ClientEvent, Config, LinkState, call, data_dir, endpoint};
use companion_protocol::{
    Empty,
    chat::{BotInput, BotsList, BotsPin, BotsSave, PinRequest},
    daemon::Shutdown,
    projects::{Create, CreateRequest},
};

type Done<T = ()> = Result<T, Box<dyn Error>>;

/// The folder of `OROLE_HOME`, never the one of the installed app or one inside it.
fn home() -> Done<PathBuf> {
    if env::var_os("OROLE_HOME").is_none_or(|home| home.is_empty()) {
        return Err("Set OROLE_HOME to a temporary folder first.".into());
    }
    let local = env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set.")?;
    let real = PathBuf::from(local).join("Orole");
    let home = fs::canonicalize(data_dir()?)?;
    if fs::canonicalize(&real).is_ok_and(|real| home.starts_with(real)) {
        return Err("OROLE_HOME is the real data folder. Use a temporary one.".into());
    }
    Ok(data_dir()?)
}

async fn fill(client: &Client, home: &std::path::Path) -> Done {
    if !call::<BotsList>(client, Empty {}).await?.is_empty() {
        return Err("This folder already has bots. Use an empty one.".into());
    }
    // The service takes names of up to 80 characters.
    let long: String = "The one that reads every invoice of the year ".repeat(2).chars().take(80).collect();
    let bots = [
        ("Chief", "blue", true),
        ("Study", "green", true),
        (long.trim(), "orange", false),
        ("Trips 🏔️ and 🍜 food", "", false),
        ("עוזר אישי לבית", "", false),
        ("مساعد السفر", "violet", false),
        ("Household", "", false),
    ];
    for (name, color, pinned) in bots {
        let input = BotInput { name: name.into(), color: color.into(), ..Default::default() };
        let id = call::<BotsSave>(client, input).await?.id;
        if pinned {
            call::<BotsPin>(client, PinRequest { id, pinned }).await?;
        }
    }
    for name in ["website", "companion"] {
        let path = home.join("seed").join(name);
        fs::create_dir_all(&path)?;
        let path = path.to_string_lossy().into_owned();
        call::<Create>(client, CreateRequest { name: name.into(), path }).await?;
    }
    println!("Added {} bots and 2 projects.", bots.len());
    Ok(())
}

async fn run() -> Done {
    let home = home()?;
    let pipe = fs::File::options().read(true).write(true).open(endpoint(&home)?);
    let mine = pipe.is_err_and(|err| err.kind() == ErrorKind::NotFound);
    let config = Config {
        data_dir: home.clone(),
        daemon_exe: env::var_os("COMPANION_DAEMON").map(PathBuf::from),
        app_version: env!("CARGO_PKG_VERSION").into(),
    };
    let (client, events) = Client::start(config);
    loop {
        match events.recv().await? {
            ClientEvent::Link(LinkState::Ready { .. }) => break,
            ClientEvent::Link(LinkState::Stopped { reason }) => return Err(reason.into()),
            _ => {}
        }
    }
    let filled = fill(&client, &home).await;
    // One that was there already belongs to somebody else.
    if mine {
        call::<Shutdown>(&*client, Empty {}).await?;
    }
    filled
}

fn main() -> Done {
    futures::executor::block_on(run())
}
