//! A short message at the bottom that goes away by itself, with at most one thing to do.

use std::{rc::Rc, time::Duration};

use gpui_kit::{
    App, AppContext, Context, Entity, FontWeight, Global, InteractiveElement, IntoElement, ParentElement,
    Render, Role, SharedString, StatefulInteractiveElement, Styled, Task, Window, base::TestSupportExt, div,
    prelude::FluentBuilder, px,
};

use super::{control, motion, theme};

const SHORT: Duration = Duration::from_millis(2600);
const LONG: Duration = Duration::from_secs(6);
const LEAVE: Duration = Duration::from_millis(320);

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub struct Toast {
    text: SharedString,
    long: bool,
    action: Option<(SharedString, Act)>,
}

impl Toast {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), long: false, action: None }
    }

    /// What went wrong, and why. It stays long enough to be read.
    pub fn problem(text: impl Into<SharedString>) -> Self {
        Self { long: true, ..Self::new(text) }
    }

    /// Says what went wrong, if something did.
    pub fn if_failed(done: Task<Result<(), String>>, cx: &mut App) {
        cx.spawn(async move |cx| {
            if let Err(problem) = done.await {
                cx.update(|cx| Self::problem(problem).show(cx));
            }
        })
        .detach();
    }

    /// Says `done` once it is, or what went wrong.
    pub fn after(task: Task<Result<(), String>>, done: String, cx: &mut App) {
        cx.spawn(async move |cx| {
            let toast = task.await.map_or_else(Self::problem, |()| Self::new(done));
            cx.update(|cx| toast.show(cx));
        })
        .detach();
    }

    /// Such as "Undo". The toast then stays longer.
    pub fn action(
        mut self,
        name: impl Into<SharedString>,
        act: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((name.into(), Rc::new(act)));
        self
    }

    /// Takes the place of the toast that is there.
    pub fn show(self, cx: &mut App) {
        layer(cx).update(cx, |toasts, cx| {
            toasts.toast = Some(self);
            toasts.number += 1;
            toasts.shown = true;
            toasts.wait(cx);
            cx.notify();
        });
    }
}

struct Layer(Entity<Toasts>);

impl Global for Layer {}

pub(super) fn init(cx: &mut App) {
    let layer =
        cx.new(|_| Toasts { toast: None, number: 0, shown: false, held: false, leave: Task::ready(()) });
    cx.set_global(Layer(layer));
}

pub(super) fn layer(cx: &App) -> Entity<Toasts> {
    cx.global::<Layer>().0.clone()
}

pub(super) struct Toasts {
    toast: Option<Toast>,
    number: usize,
    /// False while it leaves.
    shown: bool,
    /// The pointer is on it.
    held: bool,
    leave: Task<()>,
}

impl Toasts {
    fn wait(&mut self, cx: &mut Context<Self>) {
        let Some(toast) = self.toast.as_ref().filter(|_| !self.held) else { return };
        let time = if toast.long || toast.action.is_some() { LONG } else { SHORT };
        self.leave = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(time).await;
            let _ = this.update(cx, Self::hide);
        });
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        self.shown = false;
        self.held = false;
        cx.notify();
        self.leave = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LEAVE).await;
            let _ = this.update(cx, |this, cx| {
                this.toast = None;
                cx.notify();
            });
        });
    }
}

impl Render for Toasts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(Toast { text, action, .. }) = self.toast.clone() else { return div().into_any_element() };
        let undo = control::focus_of(&"toast-action".into(), window, cx);
        let ring = control::ring(&undo, px(3.), false, window, cx);
        let theme = theme(cx);
        let action = action.filter(|_| self.shown).map(|(name, act)| {
            div()
                .id("act")
                .test_support()
                .role(Role::Button)
                .aria_label(name.clone())
                .track_focus(&undo.tab_stop(true))
                .relative()
                .font_weight(FontWeight::SEMIBOLD)
                .underline()
                .hover(|style| style.opacity(0.8))
                .active(motion::press)
                .child(name)
                .children(ring)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let act = act.clone();
                    this.hide(cx);
                    window.defer(cx, move |window, cx| act(window, cx));
                }))
        });
        let toast = div()
            .id("toast")
            .test_support()
            .role(Role::Status)
            .aria_label(text.clone())
            .occlude()
            .relative()
            .flex()
            .items_center()
            .gap(px(14.))
            .max_w(px(560.))
            .px(px(16.))
            .py(px(8.))
            .rounded(px(18.))
            .bg(theme.primary)
            .text_color(theme.primary_foreground)
            .child(div().min_w_0().child(text))
            .children(action)
            .on_hover(cx.listener(|this, over, _, cx| {
                this.held = *over && this.shown;
                if this.held {
                    this.leave = Task::ready(());
                } else if this.shown {
                    this.wait(cx);
                }
            }));
        div()
            .absolute()
            .bottom(px(24.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(motion::arrive(toast, ("open", self.number), self.shown))
            .map(IntoElement::into_any_element)
    }
}
