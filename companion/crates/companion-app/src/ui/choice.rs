//! One of a few, side by side. The thumb springs to the one that is chosen.

use std::rc::Rc;

use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, TextRun, Toggled, Window,
    base::{A11yDisabledExt, TestSupportExt},
    div, font,
    prelude::FluentBuilder,
    px,
};

use super::{
    control::{self, DISABLED},
    motion, theme, tooltip,
};

type Change = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Choice {
    id: ElementId,
    name: SharedString,
    options: Vec<SharedString>,
    chosen: usize,
    disabled: Option<SharedString>,
    change: Option<Change>,
}

impl Choice {
    /// `name` says what is chosen here; it is read out, not shown.
    pub fn new<O: Into<SharedString>>(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        options: impl IntoIterator<Item = O>,
        chosen: usize,
    ) -> Self {
        let options = options.into_iter().map(Into::into).collect();
        Self { id: id.into(), name: name.into(), options, chosen, disabled: None, change: None }
    }

    /// With the reason, shown on hover.
    pub fn disabled(mut self, why: impl Into<SharedString>) -> Self {
        self.disabled = Some(why.into());
        self
    }

    pub fn on_change(mut self, change: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.change = Some(Rc::new(change));
        self
    }
}

const PAD: f32 = 11.;
const EDGE: f32 = 2.;

/// The place of every option: where it starts and how wide it is.
fn places(options: &[SharedString], window: &Window, cx: &App) -> Vec<(f32, f32)> {
    let mut left = 0.;
    let place = |text: &SharedString| {
        let run = TextRun {
            len: text.len(),
            font: font(theme(cx).sans.clone()),
            color: theme(cx).foreground,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(text.clone(), px(14.), &[run], None);
        let width = f32::from(line.width).ceil() + 2. * PAD;
        let at = (left, width);
        left += width;
        at
    };
    options.iter().map(place).collect()
}

/// The thumb on its way: 0.5 is halfway the first two options. It stays inside the ends.
fn between(places: &[(f32, f32)], at: f32) -> (f32, f32) {
    let at = at.clamp(0., places.len().saturating_sub(1) as f32);
    let get = |index: f32| places.get(index as usize).copied().unwrap_or_default();
    let ((from, narrow), (to, wide), part) = (get(at.floor()), get(at.ceil()), at.fract());
    (from + (to - from) * part, narrow + (wide - narrow) * part)
}

fn next(key: &str, chosen: usize, count: usize) -> Option<usize> {
    match key {
        "left" | "up" => Some((chosen + count - 1) % count),
        "right" | "down" => Some((chosen + 1) % count),
        "home" => Some(0),
        "end" => Some(count - 1),
        _ => None,
    }
}

impl RenderOnce for Choice {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = control::focus_of(&self.id, window, cx);
        let places = places(&self.options, window, cx);
        let ring = control::ring(&focus, px(15.), false, window, cx);
        let theme = theme(cx);
        let (chosen, count) = (self.chosen, self.options.len());
        let disabled = self.disabled.is_some();
        let thumb = div()
            .absolute()
            .top(px(EDGE))
            .h(px(26.))
            .rounded(px(13.))
            .border_1()
            .border_color(theme.input)
            .bg(theme.background);
        let stops = places.clone();
        let thumb = motion::spring(thumb, "thumb", chosen as f32, move |thumb, at| {
            let (left, width) = between(&stops, at);
            thumb.left(px(EDGE + left)).w(px(width))
        });

        let options = self.options.into_iter().zip(places).enumerate().map(|(index, (text, (_, width)))| {
            let on = index == chosen;
            let change = self.change.clone().filter(|_| !disabled && !on);
            let hover = theme.foreground;
            div()
                .id(("option", index))
                .test_support()
                .role(Role::RadioButton)
                .aria_label(text.clone())
                // Windows reads the choice from `toggled`, other systems from `selected`.
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .aria_selected(on)
                .aria_position_in_set(index + 1)
                .aria_size_of_set(count)
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .w(px(width))
                .h(px(26.))
                .whitespace_nowrap()
                .text_color(if on { theme.foreground } else { theme.muted })
                .child(text)
                // Also on the chosen one: GPUI forgets to look whether the pointer left it without a hover style.
                .hover(move |style| if disabled { style } else { style.text_color(hover) })
                .when_some(change, |option, change| {
                    option.active(motion::press).on_click(move |_, window, cx| change(index, window, cx))
                })
        });

        div()
            .id(self.id)
            .test_support()
            .role(Role::RadioGroup)
            .aria_label(self.name)
            .relative()
            .flex_none()
            .flex()
            .p(px(EDGE))
            .rounded(px(15.))
            .bg(theme.accent)
            .text_size(px(14.))
            .block_mouse_except_scroll()
            .child(thumb)
            .children(options)
            .children(ring)
            .map(|choice| match self.disabled {
                Some(why) => tooltip(choice.opacity(DISABLED), why),
                None => choice.track_focus(&focus.tab_stop(true)).when_some(self.change, |choice, change| {
                    choice.on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let keys = &event.keystroke;
                        let to = next(&keys.key, chosen, count).filter(|_| !keys.modifiers.modified());
                        if let Some(to) = to {
                            cx.stop_propagation();
                            change(to, window, cx);
                        }
                    })
                }),
            })
            .a11y_disabled(disabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thumb_stays_between_the_ends() {
        let places = [(0., 40.), (40., 80.), (120., 60.)];
        assert_eq!(between(&places, 0.), (0., 40.));
        assert_eq!(between(&places, 0.5), (20., 60.));
        assert_eq!(between(&places, 2.05), (120., 60.));
        assert_eq!(between(&places, -0.05), (0., 40.));
        assert_eq!(between(&[], 0.), (0., 0.));
    }
}
