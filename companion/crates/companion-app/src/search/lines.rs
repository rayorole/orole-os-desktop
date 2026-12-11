//! What search finds, in the order it is shown, and what choosing each does.

use companion_protocol::chat::{Bot, MessageHit};
use companion_state::{Command, Found, Tab, Target, search};

use crate::app::App;

/// Of each kind that the app finds itself.
const EACH: usize = 6;

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Bot(String),
    Task(String),
    Message(MessageHit),
    Settings(Tab),
    Command(Command),
    /// Choosing it brings the bot back.
    Archived(Box<Bot>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub item: Item,
    pub group: &'static str,
    pub name: String,
    /// Quiet, after the name.
    pub detail: Option<String>,
}

/// With nothing typed: where to go.
pub fn start() -> Vec<Line> {
    let places = Command::ALL.into_iter().filter(|command| *command != Command::Quit);
    places.map(|command| command_line(command, "Go to")).collect()
}

fn command_line(command: Command, group: &'static str) -> Line {
    Line { item: Item::Command(command), group, name: command.name().into(), detail: None }
}

/// Bots, code tasks, messages, settings, commands, and archived bots at the end.
pub fn find(app: &App, query: &str, messages: &[MessageHit], archived: &[Bot]) -> Vec<Line> {
    let (mut bots, mut tasks, mut settings, mut commands) = (vec![], vec![], vec![], vec![]);
    for hit in search(app.store(), query) {
        match hit.found {
            Found::Bot(id) => {
                bots.push(Line { item: Item::Bot(id), group: "Bots", name: hit.name, detail: None })
            }
            Found::Task(id) => {
                let project = app.name_of(&Target::Task(id.clone())).and_then(|(_, project)| project);
                tasks.push(Line {
                    item: Item::Task(id),
                    group: "Code tasks",
                    name: hit.name,
                    detail: project,
                });
            }
            Found::Settings(tab) => settings.push(Line {
                item: Item::Settings(tab),
                group: "Settings",
                name: tab.name().into(),
                detail: None,
            }),
            Found::Command(command) => commands.push(command_line(command, "Commands")),
            // A project is found through its code tasks.
            Found::Project(_) => {}
        }
    }
    let said = messages.iter().map(|hit| {
        let name = app.store().bot(&hit.bot_id).map_or_else(|| "A bot".into(), |bot| bot.name.clone());
        let detail = Some(hit.snippet.clone()).filter(|snippet| !snippet.is_empty());
        Line { item: Item::Message(hit.clone()), group: "Messages", name, detail }
    });
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let back = archived.iter().filter(|bot| {
        let name = bot.name.to_lowercase();
        !words.is_empty() && words.iter().all(|word| name.contains(word.as_str()))
    });
    let back = back.take(EACH).map(|bot| Line {
        item: Item::Archived(Box::new(bot.clone())),
        group: "Archived bots",
        name: bot.name.clone(),
        detail: None,
    });
    let first = bots.into_iter().take(EACH).chain(tasks.into_iter().take(EACH));
    first.chain(said).chain(settings).chain(commands).chain(back).collect()
}
