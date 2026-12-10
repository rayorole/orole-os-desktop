use companion_theme::{Rgba as Color, mix};
use gpui_kit::{
    App, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce, Rgba, Role,
    SharedString, StatefulInteractiveElement, Styled, Toggled, Window,
    base::{A11yDisabledExt, TestSupportExt},
    div,
    prelude::FluentBuilder,
    px,
};

use super::{
    control::{self, DISABLED},
    motion, theme, tooltip,
};

type Change = Box<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    name: SharedString,
    on: bool,
    disabled: Option<SharedString>,
    change: Option<Change>,
}

impl Switch {
    /// `name` is what the line beside it says.
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool) -> Self {
        Self { id: id.into(), name: name.into(), on, disabled: None, change: None }
    }

    /// With the reason, shown on hover.
    pub fn disabled(mut self, why: impl Into<SharedString>) -> Self {
        self.disabled = Some(why.into());
        self
    }

    pub fn on_change(mut self, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.change = Some(Box::new(change));
        self
    }
}

fn between(from: Hsla, to: Hsla, share: f32) -> Hsla {
    let color = |color: Hsla| {
        let Rgba { r, g, b, a } = color.into();
        Color { r, g, b, a }
    };
    let Color { r, g, b, a } = mix(color(from), color(to), share.clamp(0., 1.));
    Rgba { r, g, b, a }.into()
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = control::focus_of(&self.id, window, cx);
        let ring = control::ring(&focus, px(10.), false, window, cx);
        let theme = theme(cx);
        let (off, full, knob) = (theme.input, theme.primary, theme.background);
        let hover = if self.on { theme.primary_hover } else { theme.typing };
        let to = if self.on { 1. } else { 0. };
        let (on, disabled) = (self.on, self.disabled.is_some());
        let track = div().absolute().inset_0().rounded(px(10.));
        let thumb = div().absolute().top(px(2.)).size(px(16.)).rounded(px(8.)).bg(knob);
        let group: SharedString = format!("switch-{}", self.id).into();

        div()
            .id(self.id)
            .group(group.clone())
            .test_support()
            .role(Role::Switch)
            .aria_label(self.name)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .relative()
            .flex_none()
            .w(px(34.))
            .h(px(20.))
            .block_mouse_except_scroll()
            .child(motion::spring(track, "track", to, move |track, at| track.bg(between(off, full, at))))
            .when(self.disabled.is_none(), |switch| {
                let tint = div().absolute().inset_0().rounded(px(10.));
                switch.child(tint.group_hover(group, move |style| style.bg(hover)))
            })
            .child(motion::spring(thumb, "thumb", to, |thumb, at| thumb.left(px(2. + 14. * at))))
            .children(ring)
            .map(|switch| match self.disabled {
                Some(why) => tooltip(switch.opacity(DISABLED), why),
                None => switch
                    .track_focus(&focus.tab_stop(true))
                    .active(motion::press)
                    .when_some(self.change, |switch, change| {
                        switch.on_click(move |_, window, cx| change(!on, window, cx))
                    }),
            })
            .a11y_disabled(disabled)
    }
}
