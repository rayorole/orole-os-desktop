//! One question over the app. The focus stays inside, and Escape or a click beside it closes it without an answer.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, FontWeight, Global, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, Role, SharedString, StatefulInteractiveElement, Styled,
    Window,
    base::{FocusTrapElement, TestSupportExt},
    div,
    prelude::FluentBuilder,
    px,
};

use super::{Button, Tick, motion, theme};
use crate::title_bar::DragStrip;

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub struct Dialog {
    title: SharedString,
    text: SharedString,
    yes: SharedString,
    no: SharedString,
    risk: bool,
    extra: Option<Extra>,
    on_yes: Act,
    on_no: Option<Act>,
}

#[derive(Clone)]
struct Extra {
    name: SharedString,
    detail: SharedString,
    on: Rc<Cell<bool>>,
}

impl Dialog {
    /// `yes` names what happens, such as "Delete bot", never "OK".
    pub fn new(
        title: impl Into<SharedString>,
        text: impl Into<SharedString>,
        yes: impl Into<SharedString>,
        on_yes: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            text: text.into(),
            yes: yes.into(),
            no: "Cancel".into(),
            risk: false,
            extra: None,
            on_yes: Rc::new(on_yes),
            on_no: None,
        }
    }

    /// For what cannot be taken back or opens this PC.
    pub fn risk(mut self) -> Self {
        self.risk = true;
        self
    }

    /// Other words than "Cancel".
    pub fn no(mut self, no: impl Into<SharedString>) -> Self {
        self.no = no.into();
        self
    }

    /// Runs when that button is pressed, not when the question is only closed.
    pub fn on_no(mut self, on_no: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_no = Some(Rc::new(on_no));
        self
    }

    /// Something more that can be done with the yes. Read `on` when that comes.
    pub fn extra(
        mut self,
        name: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        on: Rc<Cell<bool>>,
    ) -> Self {
        self.extra = Some(Extra { name: name.into(), detail: detail.into(), on });
        self
    }

    /// Asks it now, in place of a question that is still open.
    pub fn open(self, window: &mut Window, cx: &mut App) {
        let layer = cx.global::<Layer>().0.clone();
        layer.update(cx, |layer, cx| {
            if layer.dialog.is_none() {
                layer.before = window.focused(cx);
            }
            layer.dialog = Some(self);
            layer.cancel.clone().focus(window, cx);
            cx.notify();
        });
    }
}

struct Layer(Entity<Dialogs>);

impl Global for Layer {}

pub(super) fn init(cx: &mut App) {
    let layer = cx.new(|cx| Dialogs {
        dialog: None,
        before: None,
        all: cx.focus_handle(),
        cancel: cx.focus_handle(),
    });
    cx.set_global(Layer(layer));
}

pub(super) fn layer(cx: &App) -> Entity<Dialogs> {
    cx.global::<Layer>().0.clone()
}

pub(super) struct Dialogs {
    dialog: Option<Dialog>,
    /// Where the focus goes back to.
    before: Option<FocusHandle>,
    all: FocusHandle,
    cancel: FocusHandle,
}

impl Dialogs {
    /// Whether it was still open.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dialog.take().is_none() {
            return false;
        }
        match self.before.take() {
            Some(before) => before.focus(window, cx),
            None => window.blur(cx),
        }
        cx.notify();
        true
    }

    /// Closes it and then does `act`, outside this update, so that it may ask the next question.
    fn answer(&mut self, act: Option<Act>, window: &mut Window, cx: &mut Context<Self>) {
        if self.close(window, cx)
            && let Some(act) = act
        {
            window.defer(cx, move |window, cx| act(window, cx));
        }
    }

    fn panel(&self, dialog: &Dialog, cx: &mut Context<Self>) -> AnyElement {
        let (on_yes, on_no) = (dialog.on_yes.clone(), dialog.on_no.clone());
        let yes = if dialog.risk { Button::risk } else { Button::main };
        let buttons = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .mt(px(18.))
            .child(
                Button::plain("no", dialog.no.clone())
                    .track_focus(&self.cancel)
                    .on_click(cx.listener(move |this, _, window, cx| this.answer(on_no.clone(), window, cx))),
            )
            .child(yes("yes", dialog.yes.clone()).on_click(
                cx.listener(move |this, _, window, cx| this.answer(Some(on_yes.clone()), window, cx)),
            ));
        let this = cx.entity();
        let extra = dialog.extra.clone().map(|Extra { name, detail, on }| {
            let tick = Tick::new("extra", name, on.get(), move |now, _, cx| {
                on.set(now);
                this.update(cx, |_, cx| cx.notify());
            });
            div().mt(px(14.)).child(tick.detail(detail))
        });
        let theme = theme(cx);
        let panel = div()
            .id("dialog")
            .test_support()
            .role(Role::AlertDialog)
            .aria_label(dialog.title.clone())
            .aria_description(dialog.text.clone())
            .occlude()
            .relative()
            .w(px(402.))
            .p(px(20.))
            .rounded(theme.radius_large)
            .border_1()
            .border_color(if theme.dark { theme.input } else { theme.border })
            .bg(theme.popover)
            .shadow(theme.shadow.to_vec())
            .child(
                div()
                    .text_size(px(16.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(dialog.title.clone()),
            )
            .child(
                div()
                    .id("text")
                    .mt(px(6.))
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .text_color(theme.muted)
                    .child(dialog.text.clone()),
            )
            .children(extra)
            .child(buttons);
        motion::arrive(panel, "open", true).into_any_element()
    }
}

impl Render for Dialogs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(dialog) = self.dialog.clone() else { return div().into_any_element() };
        let panel = self.panel(&dialog, cx);
        let veil = div()
            .id("veil")
            .absolute()
            .inset_0()
            .occlude()
            .bg(theme(cx).veil)
            .on_click(cx.listener(|this, _, window, cx| this.answer(None, window, cx)));
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.answer(None, window, cx);
                }
            }))
            .child(veil)
            // The window can still be moved.
            .child(DragStrip)
            .child(panel)
            .focus_trap("trap", &self.all)
            .map(IntoElement::into_any_element)
    }
}
