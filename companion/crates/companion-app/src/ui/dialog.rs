//! One question over the app. The focus stays inside, and Escape or a click beside it closes it without an answer.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyElement, App, AppContext, Context, Div, Entity, FocusHandle, FontWeight, Global, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Window,
    base::{FocusTrapElement, TestSupportExt},
    component::scroll::{Scrollbar, ScrollbarMode},
    div, point,
    prelude::FluentBuilder,
    px,
};

use super::{Button, Tick, UiTheme, motion, theme};
use crate::title_bar::DragStrip;

/// Stays free above and below it in a low window.
const ROOM: f32 = 16.;
const LINE: f32 = 21.;

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub struct Dialog {
    title: SharedString,
    facts: Vec<(&'static str, SharedString)>,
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
            facts: vec![],
            text: text.into(),
            yes: yes.into(),
            no: "Cancel".into(),
            risk: false,
            extra: None,
            on_yes: Rc::new(on_yes),
            on_no: None,
        }
    }

    /// What has to be known before a yes, each with its name. It stays in view above the text, however long that is.
    pub fn facts<T: Into<SharedString>>(
        mut self,
        facts: impl IntoIterator<Item = (&'static str, T)>,
    ) -> Self {
        self.facts = facts.into_iter().map(|(name, fact)| (name, fact.into())).collect();
        self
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

    /// All of it, for a screen reader.
    fn said(&self) -> String {
        let facts = self.facts.iter().map(|(name, fact)| format!("{name}: {fact}\n"));
        facts.chain([self.text.to_string()]).collect()
    }

    /// Asks it now, in place of a question that is still open.
    pub fn open(self, window: &mut Window, cx: &mut App) {
        let layer = cx.global::<Layer>().0.clone();
        layer.update(cx, |layer, cx| {
            if layer.dialog.is_none() {
                layer.before = window.focused(cx);
            }
            layer.dialog = Some(self);
            layer.scroll = ScrollHandle::new();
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
        scroll: ScrollHandle::new(),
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
    /// Of the text.
    scroll: ScrollHandle,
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

    /// The keys that nothing else in it uses scroll the text. Whether this was one of them.
    fn scroll(&self, key: &str) -> bool {
        let (at, most) = (-self.scroll.offset().y, self.scroll.max_offset().y);
        let page = self.scroll.bounds().size.height - px(LINE);
        let to = match key {
            "up" => at - px(LINE * 2.),
            "down" => at + px(LINE * 2.),
            "pageup" => at - page,
            "pagedown" => at + page,
            "home" => px(0.),
            "end" => most,
            _ => return false,
        };
        self.scroll.set_offset(point(px(0.), -to.min(most).max(px(0.))));
        true
    }

    fn text(&self, dialog: &Dialog, theme: &UiTheme) -> Div {
        let text = div()
            .id("dialog-view")
            .test_support()
            .min_h_0()
            // Half a line shows that there is more.
            .max_h(px(LINE * 15.5))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .text_color(theme.muted)
            .child(div().id("dialog-text").test_support().child(dialog.text.clone()));
        // Beside the text, and always there when that is longer: a cut text can look complete.
        let bar = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right(px(-16.))
            .child(Scrollbar::vertical(&self.scroll).mode(ScrollbarMode::Always));
        let above = if dialog.facts.is_empty() { 6. } else { 12. };
        div().relative().min_h_0().flex().flex_col().mt(px(above)).child(text).child(bar)
    }

    fn panel(&self, dialog: &Dialog, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (on_yes, on_no) = (dialog.on_yes.clone(), dialog.on_no.clone());
        let yes = if dialog.risk { Button::risk } else { Button::main };
        let buttons = div()
            .flex_none()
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
            div().flex_none().mt(px(14.)).child(tick.detail(detail))
        });
        let theme = theme(cx);
        let panel = div()
            .id("dialog")
            .test_support()
            .role(Role::AlertDialog)
            .aria_label(dialog.title.clone())
            .aria_description(dialog.said())
            .occlude()
            .relative()
            .flex()
            .flex_col()
            .w(px(if dialog.facts.is_empty() { 402. } else { 480. }))
            .max_h(window.viewport_size().height - px(ROOM * 2.))
            .p(px(20.))
            .rounded(theme.radius_large)
            .border_1()
            .border_color(if theme.dark { theme.input } else { theme.border })
            .bg(theme.popover)
            .shadow(theme.shadow.to_vec())
            .child(
                div()
                    .flex_none()
                    .text_size(px(16.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(dialog.title.clone()),
            )
            .children((!dialog.facts.is_empty()).then(|| facts(dialog, theme)))
            .children((!dialog.text.is_empty()).then(|| self.text(dialog, theme)))
            .children(extra)
            .child(buttons);
        motion::arrive(panel, "open", true).into_any_element()
    }
}

fn facts(dialog: &Dialog, theme: &UiTheme) -> Div {
    let facts = dialog.facts.iter().map(|(name, fact)| {
        div()
            .id(*name)
            .test_support()
            .role(Role::Label)
            .aria_label(format!("{name}: {fact}"))
            .flex()
            .gap(px(12.))
            .child(div().flex_none().w(px(72.)).text_color(theme.muted).child(*name))
            .child(div().flex_1().min_w_0().child(fact.clone()))
    });
    let all = div().flex_none().mt(px(10.)).flex().flex_col().gap(px(4.));
    all.text_size(px(13.)).line_height(px(19.)).children(facts)
}

impl Render for Dialogs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(dialog) = self.dialog.clone() else { return div().into_any_element() };
        let panel = self.panel(&dialog, window, cx);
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
                let key = event.keystroke.key.as_str();
                if key == "escape" {
                    cx.stop_propagation();
                    this.answer(None, window, cx);
                } else if !event.keystroke.modifiers.modified() && this.scroll(key) {
                    cx.stop_propagation();
                    cx.notify();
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
