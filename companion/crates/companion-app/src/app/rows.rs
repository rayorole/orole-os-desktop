//! What the owner does to a bot or a task from its row. Each gives a sentence to show when it did not work.

use std::path::Path;

use companion_client::{DISCONNECTED, Daemon, NOT_SENT, call};
use companion_protocol::{DaemonEvent, Id, RpcError, agents, chat, projects};
use companion_state::{Row, Target};
use gpui_kit::{AppContext, Context, Task};

use super::{App, Route, now_ms};

/// `Err` says what happened, in words for the owner.
pub type Done = Task<Result<(), String>>;

const TOO_LATE: &str = "timeout";

/// Whether it ran is not known after some errors, so then only those are told.
pub(super) fn say(what: &str, error: &RpcError) -> String {
    let why = why(error);
    if error.is(DISCONNECTED) {
        why
    } else if error.is(TOO_LATE) || error.is("bad_reply") {
        format!("{why} Check if it was done before you try again.")
    } else {
        format!("{what} {why}")
    }
}

/// For a question that changes nothing, this is enough after what did not work.
pub(super) fn why(error: &RpcError) -> String {
    if error.is(TOO_LATE) { "The service did not answer in time.".into() } else { sentence(&error.message) }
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

fn same_folder(a: &str, b: &str) -> bool {
    let plain = |path: &str| {
        let real = std::fs::canonicalize(path).map(|real| real.to_string_lossy().into_owned());
        real.unwrap_or_else(|_| path.into()).replace('/', "\\").trim_end_matches('\\').to_lowercase()
    };
    plain(a) == plain(b)
}

async fn worktree_of(
    daemon: &dyn Daemon,
    task: &agents::Session,
) -> Result<Option<projects::Worktree>, RpcError> {
    let of = projects::ProjectRef { project_id: task.project_id.clone() };
    let all = call::<projects::WorktreesList>(daemon, of).await?;
    Ok(all.into_iter().find(|tree| !tree.is_main && same_folder(&tree.path, &task.dir)))
}

/// Deletes the folder of a task that does not run, also what was not committed. It may be gone already.
/// Gives the folder if something of it is still there.
/// Not with `agents.review`: the owner said yes already, and that asks again.
async fn delete_worktree(daemon: &dyn Daemon, task: Id) -> Result<Option<String>, String> {
    let kept = "The code task was not deleted.";
    let unread = |error| format!("{kept} {}", why(&error));
    let task = call::<agents::Get>(daemon, task).await.map_err(unread)?;
    if task.live {
        return Err(format!("{kept} It is still running."));
    }
    if let Some(found) = worktree_of(daemon, &task).await.map_err(unread)? {
        let remove = projects::WorktreeRemoveRequest { id: found.id, force: true };
        if let Err(error) = call::<projects::WorktreesRemove>(daemon, remove).await {
            if error.is(NOT_SENT) {
                return Err(say(kept, &error));
            }
            let unknown = [DISCONNECTED, TOO_LATE, "bad_reply"].iter().any(|code| error.is(code));
            let now = if unknown { None } else { worktree_of(daemon, &task).await.ok() };
            match now {
                None => {
                    let part = "The code task was not deleted, but a part of its worktree may be.";
                    return Err(format!("{part} {}", why(&error)));
                }
                Some(Some(tree)) if !tree.prunable => return Err(say(kept, &error)),
                // Git deletes what it can and forgets the worktree, also when a program uses the folder.
                Some(_) => {}
            }
        }
    }
    Ok(Path::new(&task.dir).exists().then_some(task.dir))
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
        let there = task.worktree_owned && task.review != agents::ReviewState::Discarded;
        local && there && !task.dir.is_empty() && !others.any(shares)
    }

    /// Stops it first. With `worktree`, its folder goes too, also what was not committed; its branch stays.
    /// Gives that folder if something of it could not be deleted.
    pub fn delete_task(
        &mut self,
        id: String,
        worktree: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<Option<String>, String>> {
        if worktree && !self.has_own_worktree(&id) {
            let why = "The code task was not deleted, because its worktree changed meanwhile. Try again.";
            return Task::ready(Err(why.into()));
        }
        let runs = self.store.task(&id).is_some_and(|task| task.live);
        let (daemon, task) = (self.daemon.clone(), Id::new(id.clone()));
        let asked = cx.background_spawn(async move {
            if runs {
                // It may have ended meanwhile. If it still runs, it is not deleted.
                let _ = call::<agents::Stop>(&*daemon, task.clone()).await;
            }
            let mut failed = "The code task was not deleted.".to_owned();
            let mut left = None;
            if worktree {
                left = delete_worktree(&*daemon, task.clone()).await?;
                failed = match &left {
                    Some(folder) => format!("{failed} What is left of its worktree is in {folder}."),
                    None => "Its worktree is deleted, but the code task is not.".into(),
                };
            }
            call::<agents::Remove>(&*daemon, task).await.map_err(|error| {
                let said = say(&failed, &error);
                // Also when it is not known whether the task went, the folder is named.
                match left.as_deref() {
                    Some(folder) if !said.contains(folder) => {
                        format!("{said} What is left of its worktree is in {folder}.")
                    }
                    _ => said,
                }
            })?;
            Ok::<_, String>(left)
        });
        cx.spawn(async move |this, cx| {
            let left = asked.await?;
            let event = DaemonEvent::AgentRemoved(Id::new(id.clone()));
            let _ = this.update(cx, |this, cx| {
                this.leave(&Route::Task(id), cx);
                this.tell(event, cx);
            });
            Ok(left)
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
        let late = "The service did not answer in time. Check if it was done before you try again.";
        assert_eq!(error("timeout", "call timed out"), late);
        assert_eq!(error(DISCONNECTED, "The request may have run."), "The request may have run.");
    }
}
