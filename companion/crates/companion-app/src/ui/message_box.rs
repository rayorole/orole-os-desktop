//! Where the owner writes. It grows with the text; Enter and Ctrl+Enter send, Shift+Enter starts a new line.

use gpui_kit::{
    AnyElement, App, AppContext, BoxShadow, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Subscription, Window,
    component::{
        Sizable,
        input::{InputEvent, Textarea, TextareaState},
    },
    div, point, px, white,
};

use super::{Button, Icon, theme};

pub enum DraftEvent {
    Changed,
    /// The text stays until [`Draft::clear`], so that nothing is lost when sending fails.
    Send(String),
    Stop,
}

/// The text of a message box and what its round button does.
pub struct Draft {
    name: SharedString,
    text: Entity<TextareaState>,
    sending: bool,
    running: bool,
    _typed: Subscription,
}

impl EventEmitter<DraftEvent> for Draft {}

impl Focusable for Draft {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.focus_handle(cx)
    }
}

impl Draft {
    pub fn new(placeholder: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = placeholder.into();
        let hint = name.clone();
        let text = cx
            .new(|cx| TextareaState::new(window, cx).auto_grow(1, 8).submit_on_enter(true).placeholder(hint));
        let typed = cx.subscribe(&text, |this, _, event: &InputEvent, cx| match event {
            InputEvent::Change => {
                cx.emit(DraftEvent::Changed);
                cx.notify();
            }
            InputEvent::PressEnter { secondary, shift } if *secondary || !shift => this.send(cx),
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
            _ => {}
        });
        Self { name, text, sending: false, running: false, _typed: typed }
    }

    pub fn text(&self, cx: &App) -> String {
        self.text.read(cx).value().to_string()
    }

    pub fn set_text(&mut self, text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.into();
        self.text.update(cx, |state, cx| state.set_value(text, window, cx));
        cx.notify();
    }

    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_text("", window, cx);
    }

    pub fn set_placeholder(
        &mut self,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        self.name = text.clone();
        self.text.update(cx, |state, cx| state.set_placeholder(text, window, cx));
    }

    /// While this is set, nothing is sent: the same text cannot go twice.
    pub fn set_sending(&mut self, sending: bool, cx: &mut Context<Self>) {
        self.sending = sending;
        cx.notify();
    }

    /// The bot or task is busy. Stop is then the round button, and a smaller one beside Send while there is text.
    pub fn set_running(&mut self, running: bool, cx: &mut Context<Self>) {
        self.running = running;
        cx.notify();
    }

    fn can_send(&self, cx: &App) -> bool {
        let text = self.text.read(cx);
        // Enter then accepts what the input method offers.
        !self.sending && !text.is_composing() && !text.value().trim().is_empty()
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if self.can_send(cx) {
            cx.emit(DraftEvent::Send(self.text(cx)));
        }
    }
}

/// Draws a [`Draft`]. Draw it from a view that observes the draft.
#[derive(IntoElement)]
pub struct MessageBox {
    draft: Entity<Draft>,
    large: bool,
    left: Vec<AnyElement>,
    right: Vec<AnyElement>,
}

impl MessageBox {
    pub fn new(draft: &Entity<Draft>) -> Self {
        Self { draft: draft.clone(), large: false, left: vec![], right: vec![] }
    }

    /// For Home: larger text, with the controls on a line of their own.
    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }

    /// Adds a control before the text, or at the start of the line under it.
    pub fn left(mut self, control: impl IntoElement) -> Self {
        self.left.push(control.into_any_element());
        self
    }

    /// Adds a control before the round button.
    pub fn right(mut self, control: impl IntoElement) -> Self {
        self.right.push(control.into_any_element());
        self
    }
}

impl RenderOnce for MessageBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let draft = self.draft.read(cx);
        let typing = draft.focus_handle(cx).is_focused(window);
        let can_send = draft.can_send(cx);
        let empty = draft.text.read(cx).value().trim().is_empty();
        let (sender, stopper) = (self.draft.clone(), self.draft.clone());
        let send = (!draft.running || !empty).then(|| {
            Button::round("send", Icon::Send, "Send")
                .disabled(!can_send)
                .on_click(move |_, _, cx| sender.update(cx, Draft::send))
        });
        let stop = draft.running.then(|| {
            let button = if empty { Button::round } else { Button::icon };
            button("stop", Icon::Stop, "Stop")
                .on_click(move |_, _, cx| stopper.update(cx, |_, cx| cx.emit(DraftEvent::Stop)))
                .into_any_element()
        });
        let (size, line) = if self.large { (17., 25.) } else { (14., 20.) };
        // The kit adds 8 px at the sides and 2 px above and below.
        let text = Textarea::new(&draft.text)
            .small()
            .appearance(false)
            .aria_label(draft.name.clone())
            .text_size(px(size))
            .line_height(px(line));
        let theme = theme(cx);
        let frame = div().id(("message-box", self.draft.entity_id())).relative().w_full().flex();
        let frame = frame.rounded(theme.radius_box).border_1();
        let right = self.right.into_iter().chain(stop);
        if self.large {
            let light = BoxShadow {
                color: white().opacity(if theme.dark { 0.12 } else { 0.34 }),
                offset: point(px(0.), px(1.)),
                blur_radius: px(0.),
                spread_radius: px(0.),
                inset: true,
            };
            return frame
                .flex_col()
                .border_color(if typing { theme.glass_typing } else { theme.glass_line })
                .bg(theme.glass)
                .shadow(vec![light])
                .child(div().min_h(px(72.)).pt(px(15.)).px(px(12.)).child(text))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .pt(px(4.))
                        .px(px(8.))
                        .pb(px(8.))
                        // Not in a box of their own, so that a long chip can give way.
                        .children(self.left)
                        .child(div().flex_1())
                        .children(right)
                        .children(send),
                );
        }
        let slot = |control: AnyElement| div().flex_none().h(px(32.)).flex().items_center().child(control);
        frame
            .items_end()
            .gap(px(4.))
            .p(px(6.))
            .border_color(if typing { theme.typing } else { theme.input })
            .bg(theme.card)
            .children(self.left.into_iter().map(slot))
            .child(div().flex_1().min_w_0().py(px(4.)).child(text))
            .children(right.map(slot))
            .children(send)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{
        ElementInputHandler, Render, TestAppContext, base,
        test::{TestInput, TestWindowExt},
    };

    use super::*;

    struct Page(Entity<Draft>);

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            MessageBox::new(&self.0)
        }
    }

    #[gpui_kit::test]
    fn enter_does_not_send_while_an_input_method_is_busy(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::ui::init(cx);
        });
        let mut made = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let draft = cx.new(|cx| Draft::new("Message", window, cx));
            made = Some(draft.clone());
            let page = cx.new(|_| Page(draft));
            base::Root::new(page, window, cx)
        });
        let (draft, sent) = (made.unwrap(), Rc::new(Cell::new(0)));
        let count = sent.clone();
        cx.update(|window, cx| {
            cx.subscribe(&draft, move |_, event, _| {
                if matches!(event, DraftEvent::Send(_)) {
                    count.set(count.get() + 1);
                }
            })
            .detach();
            draft.focus_handle(cx).focus(window, cx);
            window.render_frame(cx);
            let text = draft.read(cx).text.clone();
            let handler = ElementInputHandler::new(text.read(cx).input_bounds(), text);
            TestInput::new(handler, window).compose_text(None, "nihon", None, cx);
            window.press("enter", cx);
        });
        cx.run_until_parked();
        assert_eq!(sent.get(), 0);
        cx.update(|window, cx| {
            let text = draft.read(cx).text.clone();
            let handler = ElementInputHandler::new(text.read(cx).input_bounds(), text);
            TestInput::new(handler, window).commit_text("Nihon", cx);
            window.press("enter", cx);
        });
        cx.run_until_parked();
        assert_eq!(sent.get(), 1);
    }
}
