//! Sends what is in the message box, once.

use std::time::Duration;

use gpui_kit::{App as Cx, Context, Task, Window};
use uuid::Uuid;

use super::{
    Home,
    choices::{BOTS, NO_BOT, NO_PROJECT, PROJECTS},
    scene::Scene,
};
use crate::{
    app::{App, NewTask, NotSent, Route, Start},
    ui::Toast,
};

/// The companion is under the water by then.
const DIVE: Duration = Duration::from_millis(300);
/// After this it is said that it takes a while.
const SLOW: Duration = Duration::from_millis(900);

#[derive(Clone, PartialEq)]
enum To {
    Bot(String),
    Task(NewTask),
}

#[derive(Clone)]
pub(super) struct Sent {
    to: To,
    text: String,
    /// The service does what has the same key once.
    key: String,
}

type Answer = Task<Result<Route, NotSent>>;

impl Home {
    pub(super) fn send(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending || self.adding || text.is_empty() {
            return;
        }
        if self.gone(cx).is_some() {
            // That is on screen as soon as nothing else is.
            self.problem = None;
            return cx.notify();
        }
        let to = match self.target(cx) {
            Ok(to) => to,
            Err(problem) => {
                self.problem = Some(problem.into());
                return cx.notify();
            }
        };
        self.problem = None;
        self.set_sending(true, cx);
        self.scene.update(cx, Scene::dive);
        let text = text.to_owned();
        let start = self.app.read(cx).start();
        // Only this says which agent the task can have. If it fails, `go` says so.
        let agents = matches!(to, To::Task(_)).then(|| self.app.update(cx, App::ask_agents));
        cx.spawn_in(window, async move |this, cx| {
            let dived = cx.background_executor().timer(DIVE);
            if let Some(agents) = agents {
                let _ = agents.await;
            }
            let (sent, answer) = match this.update(cx, |this, cx| this.go(to, text, cx)) {
                Ok(Ok(sent)) => sent,
                Ok(Err(why)) => {
                    let _ = this.update(cx, |this, cx| this.failed(why, None, start, cx));
                    return;
                }
                Err(_) => return,
            };
            match answer.await {
                Ok(route) => {
                    if this.read_with(cx, |this, cx| this.scene.read(cx).moves(cx)).unwrap_or(false) {
                        dived.await;
                    }
                    let _ = this.update_in(cx, |this, window, cx| this.arrived(sent, route, window, cx));
                }
                Err(NotSent { why, unsure }) => {
                    let _ = this.update(cx, |this, cx| this.failed(why, unsure.then_some(sent), start, cx));
                }
            }
        })
        .detach();
    }

    /// What is on screen now, or what has to be done first. The model comes later.
    fn target(&self, cx: &Context<Self>) -> Result<To, &'static str> {
        let app = self.app.read(cx);
        let (to, list, ask) = match app.start() {
            Start::Bot => (self.bot.as_ref().map(|bot| To::Bot(bot.id.clone())), BOTS, NO_BOT),
            Start::Task => {
                let full_access = self.has_full_access(cx);
                let task = |project: String| To::Task(NewTask { project, full_access, ..Default::default() });
                (self.project.as_ref().map(|project| task(project.id.clone())), PROJECTS, NO_PROJECT)
            }
        };
        let wait = "The service is not connected yet. Try again in a moment.";
        to.ok_or(if app.loaded(list) { ask } else { wait })
    }

    fn go(&mut self, mut to: To, text: String, cx: &mut Context<Self>) -> Result<(Sent, Answer), String> {
        if let To::Task(task) = &mut to {
            match self.app.read(cx).agents() {
                Some(Ok(_)) => {}
                Some(Err(why)) => {
                    return Err(format!("The code task did not start. {why} You can try again."));
                }
                // The accounts changed just now.
                None => return Err("The code task did not start. You can try again.".into()),
            }
            let none = "No AI for code tasks is installed on this PC. Open Orole OS to add one.";
            let model = self.chosen_model(cx).ok_or_else(|| self.gone(cx).unwrap_or_else(|| none.into()))?;
            (task.agent, task.model) = (model.agent, model.id);
            // Never more than was on screen.
            task.full_access &= self.has_full_access(cx);
        }
        let again = self.unsure.take().filter(|sent| sent.to == to && sent.text == text);
        let key = again.map_or_else(|| Uuid::new_v4().to_string(), |sent| sent.key);
        let sent = Sent { to, text, key };
        let (text, key) = (sent.text.clone(), sent.key.clone());
        let answer = match sent.to.clone() {
            To::Bot(id) => {
                let answer = self.app.update(cx, |app, cx| app.send_to_bot(&id, text, key, cx));
                cx.background_executor().spawn(async move { answer.await.map(|()| Route::Bot(id)) })
            }
            To::Task(task) => {
                let answer = self.app.update(cx, |app, cx| app.start_task(task, text, key, cx));
                cx.background_executor().spawn(async move { answer.await.map(Route::Task) })
            }
        };
        Ok((sent, answer))
    }

    fn set_sending(&mut self, sending: bool, cx: &mut Context<Self>) {
        self.sending = sending;
        self.slow = None;
        if sending {
            self.slow = Some((
                false,
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SLOW).await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some((slow, _)) = &mut this.slow {
                            *slow = true;
                            cx.notify();
                        }
                    });
                }),
            ));
        }
        self.hold_draft(cx);
    }

    pub(super) fn set_adding(&mut self, adding: bool, cx: &mut Context<Self>) {
        self.adding = adding;
        self.hold_draft(cx);
        cx.notify();
    }

    fn hold_draft(&mut self, cx: &mut Context<Self>) {
        let held = self.sending || self.adding;
        self.draft.update(cx, |draft, cx| draft.set_sending(held, cx));
    }

    fn arrived(&mut self, sent: Sent, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        self.set_sending(false, cx);
        self.draft.update(cx, |draft, cx| {
            // Something may have been added meanwhile.
            if draft.text(cx).trim() == sent.text {
                draft.clear(window, cx);
            }
        });
        (self.bot, self.project, self.model, self.full_access) = (None, None, None, None);
        self.app.update(cx, |app, cx| {
            app.change_ui(
                move |ui| match &sent.to {
                    To::Bot(id) => ui.last_bot = id.clone(),
                    To::Task(task) => ui.last_project = task.project.clone(),
                },
                cx,
            );
            // The owner may have opened something else meanwhile.
            if *app.route() == Route::Home {
                app.go(route, cx);
            }
        });
        self.refresh(cx);
    }

    /// The text stays.
    fn failed(&mut self, why: String, unsure: Option<Sent>, start: Start, cx: &mut Context<Self>) {
        self.set_sending(false, cx);
        if !self.here {
            let app = self.app.clone();
            let open = move |_: &mut Window, cx: &mut Cx| app.update(cx, |app, cx| app.go_home(start, cx));
            Toast::problem(why.clone()).action("Open", open).show(cx);
        }
        self.unsure = unsure;
        self.problem = Some(why.into());
        self.scene.update(cx, Scene::come_up);
        cx.notify();
    }
}
