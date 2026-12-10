//! What the owner starts from Home and from New bot.

use std::path::PathBuf;

use companion_client::{DISCONNECTED, NOT_SENT, call};
use companion_protocol::{DaemonEvent, Empty, RpcError, agents, chat, projects};
use companion_state::{Changes, Snapshot};
use gpui_kit::{AppContext, Context, Task};

use super::{App, now_ms, rows::say};

/// A message or a code task that did not get an answer it could go on with.
#[derive(Debug, PartialEq, Eq)]
pub struct NotSent {
    /// What happened and what to do, in words for the owner.
    pub why: String,
    /// It may have arrived. Use the same key when the owner sends it again.
    pub unsure: bool,
}

impl NotSent {
    /// `what` did not happen, `check` is what to do when that is not certain.
    fn new(what: &str, check: &str, error: &RpcError) -> Self {
        let unsure = [DISCONNECTED, "timeout", "bad_reply"].iter().any(|code| error.is(code));
        let why = if unsure {
            check.into()
        } else if error.is(NOT_SENT) {
            format!("{what} The service is not connected. Try again in a moment.")
        } else {
            format!("{} You can try again.", say(what, error))
        };
        Self { why, unsure }
    }
}

/// A code task in the folder of a project. The choices count for this task only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewTask {
    /// The id of the project.
    pub project: String,
    /// The id of the agent, such as `claude`.
    pub agent: String,
    /// Empty when the agent names no models.
    pub model: String,
    /// The owner said yes to this: it never asks.
    pub full_access: bool,
}

impl App {
    /// The service stores a message with the same `nonce` once.
    pub fn send_to_bot(
        &mut self,
        bot: &str,
        text: String,
        nonce: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), NotSent>> {
        let message =
            chat::SendRequest { bot_id: bot.into(), text, client_nonce: nonce, ..Default::default() };
        let asked = self.call::<chat::Send>(message, cx);
        cx.background_spawn(async move {
            let check =
                "It is not known whether your message arrived. Look in the chat before you send it again.";
            asked.await.map(drop).map_err(|error| NotSent::new("Your message was not sent.", check, &error))
        })
    }

    /// Gives the id of the task. The service starts one task for the same `key`.
    pub fn start_task(
        &mut self,
        task: NewTask,
        prompt: String,
        key: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<String, NotSent>> {
        use agents::PermissionMode::{Manual, Yolo};
        let spec = agents::StartSpec {
            kind: task.agent,
            project_id: task.project,
            model: task.model,
            prompt,
            mode: agents::Mode::Structured,
            permission_mode: if task.full_access { Yolo } else { Manual },
            confirm_yolo: task.full_access,
            key,
            ..Default::default()
        };
        let asked = self.call::<agents::Start>(spec, cx);
        cx.spawn(async move |this, cx| {
            let check =
                "It is not known whether the code task started. Look under Code tasks before you try again.";
            let task =
                asked.await.map_err(|error| NotSent::new("The code task did not start.", check, &error))?;
            let id = task.id.clone();
            let _ = this.update(cx, |this, cx| this.tell(DaemonEvent::AgentUpdated(Box::new(task)), cx));
            Ok(id)
        })
    }

    /// Gives the id of the bot. Everything but these two is as the service makes it.
    pub fn create_bot(
        &mut self,
        name: String,
        instructions: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<String, String>> {
        let since = self.store.revision();
        let bot = chat::BotInput { name, instructions, ..Default::default() };
        let asked = self.call::<chat::BotsSave>(bot, cx);
        cx.spawn(async move |this, cx| {
            let bot = asked.await.map_err(|error| say("The bot was not made.", &error))?;
            let id = bot.id.clone();
            let _ = this.update(cx, |this, cx| {
                let changes = this.store.put_bot(bot, since);
                this.changed(changes, cx);
            });
            Ok(id)
        })
    }

    /// Makes the folder a project, or finds the project it already is. Gives its id once the list has it.
    pub fn add_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) -> Task<Result<String, String>> {
        let (daemon, link) = (self.daemon.clone(), self.links);
        let path = folder.to_string_lossy().into_owned();
        let since = self.store.revision();
        let asked = cx.background_spawn(async move {
            let new = projects::CreateRequest { path, ..Default::default() };
            let project = call::<projects::Create>(&*daemon, new).await?;
            Ok((project.id, call::<projects::List>(&*daemon, Empty {}).await.ok()))
        });
        cx.spawn(async move |this, cx| {
            let (id, projects) = asked.await.map_err(|error| say("The folder was not added.", &error))?;
            let _ = this.update(cx, |this, cx| {
                if this.links == link && projects.is_some() {
                    let changes =
                        this.store.load(Snapshot { since, projects, ..Default::default() }, now_ms());
                    this.loaded |= Changes::PROJECTS;
                    this.changed(changes, cx);
                }
            });
            Ok(id)
        })
    }
}
