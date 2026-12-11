//! A new name, typed in the row itself.

use companion_state::Target;
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Styled, Subscription, Window,
    component::input::{Input, InputEvent, InputState},
    div, px,
};

use super::{Sidebar, lines::Spot};
use crate::ui::{ROW_HEIGHT, Toast, theme};

pub(super) struct Rename {
    pub(super) target: Target,
    before: String,
    text: Entity<InputState>,
    /// The new name is on its way.
    saving: bool,
    _typed: Subscription,
}

impl Rename {
    /// With the same places as in a [`crate::ui::Row`], so that the text stays where it is.
    pub(super) fn draw(&self, lead: AnyElement, cx: &mut Context<Sidebar>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let input = Input::new(&self.text)
            .appearance(false)
            .disabled(self.saving)
            .aria_label("New name")
            .px(px(0.))
            .h(ROW_HEIGHT)
            .text_size(px(14.))
            .line_height(px(21.));
        let line =
            div().absolute().inset_0().rounded(theme.radius_small).border_1().border_color(theme.typing);
        div()
            .relative()
            .flex()
            .items_center()
            .gap(px(9.))
            .h(ROW_HEIGHT)
            .px(px(8.))
            .rounded(theme.radius_small)
            .bg(theme.background)
            .child(line)
            .child(div().flex_none().size(px(16.)).flex().items_center().justify_center().child(lead))
            .child(div().flex_1().min_w_0().child(input))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.end_rename(window, cx);
                }
            }))
    }
}

impl Sidebar {
    pub(super) fn start_rename(&mut self, target: &Target, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.lines.row(target) else { return };
        let before = row.name.clone();
        let text = cx.new(|cx| InputState::new(window, cx).default_value(before.clone()));
        let typed = cx.subscribe_in(&text, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.save_name(window, cx),
            _ => {}
        });
        text.update(cx, |text, cx| {
            text.focus(window, cx);
            text.select_all(window, cx);
        });
        self.at = Some(Spot::Row(target.clone()));
        self.rename = Some(Rename { target: target.clone(), before, text, saving: false, _typed: typed });
        self.refresh(cx);
        cx.notify();
    }

    /// The old name stays until the service has the new one. When it refuses, the text can be corrected.
    fn save_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.as_mut().filter(|rename| !rename.saving) else { return };
        let name = rename.text.read(cx).value().trim().to_owned();
        if name.is_empty() || name == rename.before {
            return self.end_rename(window, cx);
        }
        rename.saving = true;
        let (target, text) = (rename.target.clone(), rename.text.clone());
        let done = self.app.update(cx, |app, cx| app.rename(&target, name, cx));
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update_in(cx, |this, window, cx| {
                // Escape may have ended it, and another may have started.
                let mine = this.rename.as_mut().filter(|rename| rename.text == text);
                let typing = text.focus_handle(cx).is_focused(window);
                match (&done, mine) {
                    (Err(_), Some(rename)) if typing => rename.saving = false,
                    (_, Some(_)) => this.end_rename(window, cx),
                    (_, None) => {}
                }
                if let Err(problem) = done {
                    Toast::problem(problem).show(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn end_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.take() else { return };
        if rename.text.focus_handle(cx).is_focused(window) {
            self.focus.focus(window, cx);
        }
        self.refresh(cx);
        cx.notify();
    }
}
