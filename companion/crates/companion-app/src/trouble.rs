//! One line at the top when the service is gone, starts again, or is older than this app. What was typed stays.

use std::time::Duration;

use companion_client::LinkState;
use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, Window, base::TestSupportExt, div, px,
};

use crate::{
    app::{App, AppEvent, Running, SERVICE_VERSION, is_older},
    platform::desktop,
    title_bar::{BUTTONS, DragStrip, HEIGHT, over_strip},
    ui::{Button, Dialog, Mark, State, theme},
};

/// A link that is back sooner than this is not worth a line that moves the page.
const LATE: Duration = Duration::from_millis(400);

pub struct Trouble {
    app: Entity<App>,
    /// Before the first link, the app is only starting.
    was_ready: bool,
    /// The link has been away for longer than [`LATE`].
    late: bool,
    waiting: Option<Task<()>>,
    /// The question about an older service comes by itself once.
    asked: bool,
    _follow: Subscription,
}

impl Trouble {
    pub fn new(app: Entity<App>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let follow = cx.subscribe_in(&app, window, |this, _, event, window, cx| {
            if matches!(event, AppEvent::Link | AppEvent::Ui) {
                this.follow(window, cx);
                cx.notify();
            }
        });
        let mut this =
            Self { app, was_ready: false, late: false, waiting: None, asked: false, _follow: follow };
        this.follow(window, cx);
        this
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = self.app.read(cx);
        self.was_ready |= matches!(app.link(), LinkState::Ready { .. });
        let away = match app.link() {
            LinkState::Connecting => self.was_ready,
            LinkState::Restarting { .. } => true,
            _ => false,
        };
        if !away {
            (self.late, self.waiting) = (false, None);
        } else if self.waiting.is_none() {
            self.waiting = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LATE).await;
                let _ = this.update(cx, |this, cx| {
                    this.late = true;
                    cx.notify();
                });
            }));
        }
        if app.older_service().is_some() && !self.asked {
            self.asked = true;
            self.ask(window, cx);
        }
    }

    /// Design 7.11: what a restart stops, and a restart only on a yes.
    fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let running = self.app.update(cx, |app, cx| app.running(cx));
        let app = self.app.clone();
        cx.spawn_in(window, async move |_, cx| {
            let running = running.await;
            let (older, text) = cx.update(|_, cx| {
                let older = app.read(cx).older_service().unwrap_or_default().to_owned();
                (older, question(&running))
            })?;
            if older.is_empty() {
                return Ok(());
            }
            let facts = facts(&older, &running);
            let restart = move |_: &mut Window, cx: &mut gpui_kit::App| app.read(cx).restart_daemon();
            let dialog = Dialog::new("Restart the service?", text, "Restart service", restart)
                .facts(facts)
                .no("Not now");
            cx.update(|window, cx| dialog.open(window, cx))
        })
        .detach();
    }

    /// `warn` when the owner has to do something.
    fn line(
        &self,
        said: SharedString,
        warn: bool,
        rest: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme(cx);
        let aside = self.app.read(cx).ui().sidebar_hidden;
        div()
            .id("trouble")
            .test_support()
            .role(Role::Alert)
            .aria_label(said.clone())
            .relative()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(HEIGHT)
            .pl(px(if aside { 46. } else { 20. }))
            .pr(BUTTONS + px(8.))
            .border_b_1()
            .border_color(if warn { theme.warn_line } else { theme.border })
            .bg(if warn { theme.warn_fill } else { theme.sidebar })
            .child(DragStrip)
            .child(div().flex_1().min_w_0().truncate().child(said))
            .children(rest)
            .into_any_element()
    }
}

fn question(running: &Running) -> String {
    if running.is_empty() {
        "Nothing is running in it now. It stops, and this app starts the newer one.".into()
    } else {
        "Restarting stops what runs in it now. It stops, and this app starts the newer one.".into()
    }
}

fn version(older: &str) -> String {
    if is_older(older, SERVICE_VERSION) {
        format!("{older}, this app has {SERVICE_VERSION}")
    } else {
        format!("{older}, an earlier build than this app")
    }
}

fn facts(older: &str, running: &Running) -> Vec<(&'static str, String)> {
    let list = |names: &[String]| if names.is_empty() { "None".to_owned() } else { names.join(", ") };
    let terminals = match running.terminals {
        0 => "None".to_owned(),
        1 => "1 open".to_owned(),
        many => format!("{many} open"),
    };
    vec![
        ("Version", version(older)),
        ("Code tasks", list(&running.tasks)),
        ("Computers", list(&running.computers)),
        ("Terminals", terminals),
    ]
}

impl Render for Trouble {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let link = self.app.read(cx).link().clone();
        let older = self.app.read(cx).older_service().is_some();
        let busy = || vec![Mark::new("trouble-mark", State::Running).small().into_any_element()];
        match link {
            LinkState::Connecting if self.was_ready && self.late => {
                self.line("Connecting to the service again.".into(), false, busy(), cx)
            }
            LinkState::Restarting { attempt } if self.late => {
                let said = format!("The service stopped. Starting it again ({attempt} of 3).");
                self.line(said.into(), false, busy(), cx)
            }
            LinkState::Stopped { reason } => {
                let app = self.app.clone();
                let logs = Button::plain("open-logs", "Open logs")
                    .small()
                    .on_click(|_, _, cx| desktop(cx).open_logs());
                let again = Button::main("try-again", "Try again")
                    .small()
                    .on_click(move |_, _, cx| app.read(cx).restart_daemon());
                let buttons = vec![over_strip(logs).into_any_element(), over_strip(again).into_any_element()];
                self.line(reason.into(), true, buttons, cx)
            }
            LinkState::Ready { .. } if older => {
                let restart = Button::plain("restart", "Restart")
                    .small()
                    .on_click(cx.listener(|this, _, window, cx| this.ask(window, cx)));
                let said = "The service is older than this app. Some things wait for a restart.";
                self.line(said.into(), true, vec![over_strip(restart).into_any_element()], cx)
            }
            _ => div().into_any_element(),
        }
    }
}
