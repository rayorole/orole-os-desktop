//! A box to tick, for something extra that is off unless the owner wants it.

use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Toggled, Window, base::TestSupportExt, div, prelude::FluentBuilder,
    px,
};

use super::{Icon, control, icon, motion, theme};

type Change = Box<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Tick {
    id: ElementId,
    name: SharedString,
    detail: Option<SharedString>,
    on: bool,
    change: Change,
}

impl Tick {
    /// `change` gets what it should be now.
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        on: bool,
        change: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { id: id.into(), name: name.into(), detail: None, on, change: Box::new(change) }
    }

    /// A second line in quiet text.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

impl RenderOnce for Tick {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = control::focus_of(&self.id, window, cx);
        let ring = control::ring(&focus, px(4.), true, window, cx);
        let theme = theme(cx);
        let (on, change) = (self.on, self.change);
        let group: SharedString = format!("tick-{}", self.id).into();
        let (line, fill) = if on { (theme.primary, theme.primary) } else { (theme.input, theme.background) };
        let over = if on { theme.primary_hover } else { theme.typing };
        let square = div()
            .relative()
            .flex_none()
            .mt(px(2.5))
            .size(px(16.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .border_1()
            .border_color(line)
            .bg(fill)
            .group_hover(group.clone(), move |style| {
                let style = style.border_color(over);
                if on { style.bg(over) } else { style }
            })
            .when(on, |square| {
                square.child(icon(Icon::Check).size(px(14.)).text_color(theme.primary_foreground))
            })
            .children(ring);
        div()
            .id(self.id)
            .group(group)
            .test_support()
            .role(Role::CheckBox)
            .aria_label(self.name.clone())
            .when_some(self.detail.clone(), |tick, detail| tick.aria_description(detail))
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .track_focus(&focus.tab_stop(true))
            .relative()
            .flex()
            .gap(px(10.))
            .active(motion::press)
            .child(square)
            .child(div().flex_1().min_w_0().child(self.name).when_some(self.detail, |text, detail| {
                text.child(
                    div().text_size(px(13.)).line_height(px(19.)).text_color(theme.muted).child(detail),
                )
            }))
            .on_click(move |_, window, cx| change(!on, window, cx))
    }
}
