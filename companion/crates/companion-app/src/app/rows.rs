//! What the owner does to a bot or a task from its row. Each gives a sentence to show when it did not work.

use companion_client::{DISCONNECTED, call};
use companion_protocol::{DaemonEvent, Id, RpcError, agents, chat};
use companion_state::{Row, Target};
use gpui_kit::{AppContext, Context, Task};

use super::{App, Route, now_ms};

/// `Err` says what happened, in words for the owner.
pub type Done = Task<Result<(), String>>;

/// Whether it ran is not known after some errors, so then only those are told.
pub(super) fn say(what: &str, error: &RpcError) -> String {
    let unsure = [DISCONNECTED, "timeout", "bad_reply"].iter().any(|code| error.is(code));
    let why = sentence(&error.message);
    if unsure { why } else { format!("{what} {why}") }
}

/// The service writes some of its errors as Go does: "the folder is in use".
fn sentence(text: &str) -> String {
    let mut letters = text.trim().chars();
    let mut text: String = letters.next().map(|first| first.to_uppercase().collect()).unwrap_or_default();
    text.push_str(letters.as_str());
    if !text.is_empty() && !text.ends_with(['.', '!', '?']) {
        text.push('.');
    }
    text
}

fn kind(target: &Target) -> &'static str {
    match target {
        Target::Bot(_) => "bot",
        Target::Task(_) => "code task",
    }
}

/// What the service tells everybody after it ran. Told here too, so that the answer is enough.
fn bot_event(id: &str, action: chat::BotAction) -> DaemonEvent {
    DaemonEvent::ChatBot(chat::BotChange { id: id.into(), action })
}

fn task_event(session: agents::Session) -> DaemonEvent {
    DaemonEvent::AgentUpdated(Box::new(session))
}

impl App {
    pub(super) fn tell(&mut self, event: DaemonEvent, cx: &mut Context<Self>) {
        let changes = self.store.apply(event, now_ms());
        self.changed(changes, cx);
    }

    pub fn pin(&mut self, target: &Target, pinned: bool, cx: &mut Context<Self>) -> Done {
        let (daemon, of) = (self.daemon.clone(), target.clone());
        let asked = cx.background_spawn(async move {
            Ok(match of {
                Target::Bot(id) => {
                    call::<chat::BotsPin>(&*daemon, chat::PinRequest { id: id.clone(), pinned }).await?;
                    bot_event(&id, chat::BotAction::Saved)
                }
                Target::Task(id) => {
                    task_event(call::<agents::SetPinned>(&*daemon, agents::PinRequest { id, pinned }).await?)
                }
            })
        });
        let done = if pinned { "pinned" } else { "unpinned" };
        let failed = format!("The {} was not {done}.", kind(target));
        cx.spawn(async move |this, cx| {
            let event = asked.await.map_err(|error| say(&failed, &error))?;
            let _ = this.update(cx, |this, cx| this.tell(event, cx));
            Ok(())
        })
    }

    pub fn rename(&mut self, target: &Target, name: String, cx: &mut Context<Self>) -> Done {
        match target {
            Target::Bot(id) => self.rename_bot(id.clone(), name, cx),
            Target::Task(id) => {
                let asked =
                    self.call::<agents::Rename>(agents::RenameRequest { id: id.clone(), title: name }, cx);
                cx.spawn(async move |this, cx| {
                    let session =
                        asked.await.map_err(|error| say("The code task was not renamed.", &error))?;
                    let _ = this.update(cx, |this, cx| this.tell(task_event(session), cx));
                    Ok(())
                })
            }
        }
    }

    /// A save replaces the whole bot, so it is read again just before.
    fn rename_bot(&mut self, id: String, name: String, cx: &mut Context<Self>) -> Done {
        let (daemon, since) = (self.daemon.clone(), self.store.revision());
        let asked = cx.background_spawn(async move {
            let bot = call::<chat::BotsGet>(&*daemon, Id::new(id)).await?;
            call::<chat::BotsSave>(&*daemon, chat::BotInput { name, ..bot.input() }).await
        });
        cx.spawn(async move |this, cx| {
            let bot = asked.await.map_err(|error| say("The bot was not renamed.", &error))?;
            let _ = this.update(cx, |this, cx| {
                let changes = this.store.put_bot(bot, since);
                this.changed(changes, cx);
            });
            Ok(())
        })
    }

    /// Its own computer is deleted for good: ask first.
    pub fn archive_bot(&mut self, id: String, cx: &mut Context<Self>) -> Done {
        let asked = self.call::<chat::BotsArchive>(Id::new(id.clone()), cx);
        cx.spawn(async move |this, cx| {
            asked.await.map_err(|error| say("The bot was not archived.", &error))?;
            let event = bot_event(&id, chat::BotAction::Archived);
            let _ = this.update(cx, |this, cx| {
                this.leave(&Route::Bot(id), cx);
                this.tell(event, cx);
            });
            Ok(())
        })
    }

    /// The name of a bot or a task on one line, and the project of a task.
    pub fn name_of(&self, target: &Target) -> Option<(String, Option<String>)> {
        let all = self.store.sidebar(now_ms(), true);
        let find = |rows: Vec<Row>| rows.into_iter().find(|row| row.target == *target).map(|row| row.name);
        let mut tasks = all.projects.into_iter();
        let task = || tasks.find_map(|group| find(group.rows).map(|name| (name, Some(group.name))));
        find(all.bots).map(|name| (name, None)).or_else(task)
    }

    /// Whether the task has a folder of its own on this PC that no other task works in.
    pub fn has_own_worktree(&self, id: &str) -> bool {
        let Some(task) = self.store.task(id) else { return false };
        let local = task.machine.is_empty() || task.machine == "local";
        let groups = self.store.sidebar(now_ms(), true).projects;
        let mut others = groups.iter().flat_map(|group| &group.rows).map(|row| row.target.id());
        let shares = |other: &str| {
            other != id
                && self.store.task(other).is_some_and(|other| other.dir.eq_ignore_ascii_case(&task.dir))
        };
        local && task.worktree_owned && !task.dir.is_empty() && !others.any(shares)
    }

    /// Stops it first. With `worktree`, its folder goes too, also what was not committed; its branch stays.
    pub fn delete_task(&mut self, id: String, worktree: bool, cx: &mut Context<Self>) -> Done {
        let runs = self.store.task(&id).is_some_and(|task| task.live);
        let (daemon, task) = (self.daemon.clone(), Id::new(id.clone()));
        let asked = cx.background_spawn(async move {
            let failed = |error| say("The code task was not deleted.", &error);
            if worktree {
                let discard = agents::ReviewRequest {
                    id: task.id.clone(),
                    decision: agents::ReviewDecision::Discard,
                    note: "".into(),
                };
                call::<agents::Review>(&*daemon, discard).await.map_err(failed)?;
                let failed = |error| say("Its worktree is deleted, but the code task is not.", &error);
                return call::<agents::Remove>(&*daemon, task).await.map_err(failed);
            }
            if runs {
                // It may have ended meanwhile. If it still runs, the service refuses to remove it.
                let _ = call::<agents::Stop>(&*daemon, task.clone()).await;
            }
            call::<agents::Remove>(&*daemon, task).await.map_err(failed)
        });
        cx.spawn(async move |this, cx| {
            asked.await?;
            let event = DaemonEvent::AgentRemoved(Id::new(id.clone()));
            let _ = this.update(cx, |this, cx| {
                this.leave(&Route::Task(id), cx);
                this.tell(event, cx);
            });
            Ok(())
        })
    }

    /// Nothing leads back to what is gone.
    fn leave(&mut self, gone: &Route, cx: &mut Context<Self>) {
        self.places.retain(|place| place != gone);
        if self.route == *gone {
            self.route = Route::Home;
            self.start = super::Start::Bot;
            self.arrived(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_are_sentences_and_never_say_more_than_is_known() {
        let error = |code, text| say("It was not deleted.", &RpcError::new(code, text));
        assert_eq!(error("internal", "the folder is in use"), "It was not deleted. The folder is in use.");
        assert_eq!(error("internal", "Why? "), "It was not deleted. Why?");
        assert_eq!(error(DISCONNECTED, "The request may have run."), "The request may have run.");
    }
}
