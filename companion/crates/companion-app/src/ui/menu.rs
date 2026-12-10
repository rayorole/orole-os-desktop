//! A button with a list that opens next to it and stays inside the window.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    Anchor, AnyElement, App, Bounds, ElementId, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, RenderOnce, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Window, anchored,
    base::{A11yDisabledExt, TestSupportExt},
    canvas, deferred, div, point,
    prelude::FluentBuilder,
    px,
};

use super::{Button, Icon, control::DISABLED, icon, motion, theme, tooltip};

type Select = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct MenuItem {
    name: SharedString,
    detail: Option<SharedString>,
    lead: Option<AnyElement>,
    checked: Option<bool>,
    disabled: Option<SharedString>,
    select: Select,
}

impl MenuItem {
    pub fn new(name: impl Into<SharedString>, select: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self {
            name: name.into(),
            detail: None,
            lead: None,
            checked: None,
            disabled: None,
            select: Rc::new(select),
        }
    }

    /// A second line in quiet text.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }

    /// For a menu in which one item is the current choice.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// With the reason, shown on hover.
    pub fn disabled(mut self, why: impl Into<SharedString>) -> Self {
        self.disabled = Some(why.into());
        self
    }
}

type Items = Box<dyn Fn(&mut Window, &mut App) -> Vec<MenuItem>>;

#[derive(IntoElement)]
pub struct Menu {
    id: ElementId,
    button: Button,
    width: Pixels,
    items: Items,
}

impl Menu {
    /// `items` is asked for while the menu is open.
    pub fn new(
        id: impl Into<ElementId>,
        button: Button,
        items: impl Fn(&mut Window, &mut App) -> Vec<MenuItem> + 'static,
    ) -> Self {
        Self { id: id.into(), button, width: px(250.), items: Box::new(items) }
    }

    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }
}

struct Open {
    open: bool,
    /// The item the arrow keys or the pointer are at.
    at: Option<usize>,
    button: FocusHandle,
    list: FocusHandle,
    scroll: ScrollHandle,
    /// Where the button was drawn last.
    place: Rc<Cell<Bounds<Pixels>>>,
}

fn set(state: &Entity<Open>, open: bool, window: &mut Window, cx: &mut App) {
    state.update(cx, |state, cx| {
        if state.open == open {
            return;
        }
        state.open = open;
        state.at = None;
        cx.notify();
        let focus = if open { &state.list } else { &state.button };
        focus.clone().focus(window, cx);
    });
}

/// The next item that can be chosen, round the ends.
fn step(off: &[bool], from: Option<usize>, down: bool) -> Option<usize> {
    let count = off.len();
    let start = from.unwrap_or(if down { count.wrapping_sub(1) } else { 0 });
    (1..=count)
        .map(|by| if down { (start.wrapping_add(by)) % count } else { (start + count * 2 - by) % count })
        .find(|index| !off[*index])
}

impl RenderOnce for Menu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| Open {
            open: false,
            at: None,
            button: cx.focus_handle(),
            list: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            place: Rc::default(),
        });
        let (open, button, place) = {
            let state = state.read(cx);
            (state.open, state.button.clone(), state.place.clone())
        };
        let panel = open.then(|| panel(&state, (self.items)(window, cx), self.width, window, cx));
        let button = self.button.track_focus(&button).opens(open).on_click(move |_, window, cx| {
            let open = state.read(cx).open;
            set(&state, !open, window, cx);
        });
        div()
            .id(self.id)
            .relative()
            .flex_none()
            .child(canvas(move |bounds, _, _| place.set(bounds), |_, _, _, _| {}).absolute().inset_0())
            .child(button)
            .children(panel)
    }
}

fn panel(
    state: &Entity<Open>,
    items: Vec<MenuItem>,
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Open { at, list, scroll, place, .. } = state.read(cx);
    let (at, list, scroll, place) = (*at, list.clone(), scroll.clone(), place.get());
    let off: Vec<bool> = items.iter().map(|item| item.disabled.is_some()).collect();
    let names: Vec<String> = items.iter().map(|item| item.name.to_lowercase()).collect();
    let selects: Vec<Select> = items.iter().map(|item| item.select.clone()).collect();
    let count = items.len();

    let on_key = {
        let (state, scroll) = (state.clone(), scroll.clone());
        move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            let key = event.keystroke.key.as_str();
            let to = match key {
                "down" => step(&off, at, true),
                "up" => step(&off, at, false),
                "home" => step(&off, None, true),
                "end" => step(&off, None, false),
                "escape" | "tab" => {
                    cx.stop_propagation();
                    return set(&state, false, window, cx);
                }
                "enter" | "space" => {
                    cx.stop_propagation();
                    if let Some(at) = at.filter(|at| !off[*at]) {
                        set(&state, false, window, cx);
                        selects[at](window, cx);
                    }
                    return;
                }
                _ if event.keystroke.modifiers.modified() => return,
                // A letter goes to the next name that starts with it.
                letter => (1..=count)
                    .map(|by| (at.unwrap_or(count - 1) + by) % count)
                    .find(|index| !off[*index] && names[*index].starts_with(letter)),
            };
            cx.stop_propagation();
            if let Some(to) = to {
                scroll.scroll_to_item(to);
                state.update(cx, |state, cx| {
                    state.at = Some(to);
                    cx.notify();
                });
            }
        }
    };
    let close = {
        let state = state.clone();
        move |event: &gpui_kit::MouseDownEvent, window: &mut Window, cx: &mut App| {
            // The button itself closes it with the click that follows.
            if !place.contains(&event.position) {
                set(&state, false, window, cx);
            }
        }
    };
    let rows: Vec<_> =
        items.into_iter().enumerate().map(|(index, item)| row(state, index, count, at, item, cx)).collect();
    let theme = theme(cx);
    let edge = px(8.);
    let list = div()
        .id("menu")
        .test_support()
        .role(Role::Menu)
        .track_focus(&list)
        .on_key_down(on_key)
        .on_mouse_down_out(close)
        .occlude()
        .relative()
        .flex()
        .flex_col()
        .w(width.min(window.viewport_size().width - edge * 2.))
        .max_h(window.viewport_size().height - edge * 2.)
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .p(px(5.))
        .rounded(theme.radius_large)
        .border_1()
        .border_color(if theme.dark { theme.input } else { theme.border })
        .bg(theme.popover)
        .shadow(theme.shadow.to_vec())
        .font_family(theme.sans.clone())
        .text_size(px(14.))
        .text_color(theme.foreground)
        .children(rows);
    let placed = anchored()
        .attach(place, Anchor::BottomLeft)
        .anchor(Anchor::TopLeft)
        .offset(point(px(0.), px(6.)))
        .snap_to_window_with_margin(edge)
        .child(motion::rise(list, "open"));
    deferred(placed).with_priority(1).into_any_element()
}

fn row(
    state: &Entity<Open>,
    index: usize,
    count: usize,
    at: Option<usize>,
    item: MenuItem,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let (over, choose) = (state.clone(), state.clone());
    let two_lines = item.detail.is_some();
    let select = item.select;
    let disabled = item.disabled.is_some();
    div()
        .id(("item", index))
        .test_support()
        .role(if item.checked.is_some() { Role::MenuItemRadio } else { Role::MenuItem })
        .aria_label(item.name.clone())
        .when_some(item.detail.clone(), |row, detail| row.aria_description(detail))
        .when_some(item.checked, |row, checked| row.aria_selected(checked))
        .aria_position_in_set(index + 1)
        .aria_size_of_set(count)
        .when(at == Some(index), |row| row.aria_active_descendant().bg(theme.menu_hover))
        .relative()
        .flex_none()
        .flex()
        .gap(px(11.))
        .px(px(10.))
        .py(px(if two_lines { 8. } else { 6. }))
        .rounded(theme.radius_small)
        .line_height(px(20.))
        .when_some(item.lead, |row, lead| {
            let slot = div().flex_none().w(px(16.)).h(px(20.)).flex().items_center().justify_center();
            row.child(slot.child(lead))
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .when(two_lines, |name| name.font_weight(FontWeight::MEDIUM))
                        .child(item.name.clone()),
                )
                .when_some(item.detail, |text, detail| {
                    text.child(
                        div().text_size(px(13.)).line_height(px(18.)).text_color(theme.muted).child(detail),
                    )
                }),
        )
        .when(item.checked == Some(true), |row| {
            let slot = div().flex_none().h(px(20.)).flex().items_center();
            row.child(slot.child(icon(Icon::Check).text_color(theme.foreground)))
        })
        .map(|row| match item.disabled {
            Some(why) => tooltip(row.opacity(DISABLED), why),
            None => row
                .on_mouse_move(move |_, _, cx| {
                    over.update(cx, |state, cx| {
                        if state.at.replace(index) != Some(index) {
                            cx.notify();
                        }
                    });
                })
                .active(motion::press)
                .on_click(move |_, window, cx| {
                    set(&choose, false, window, cx);
                    select(window, cx);
                }),
        })
        .a11y_disabled(disabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrow_keys_skip_what_is_off_and_go_round() {
        let off = [true, false, false, true];
        assert_eq!(step(&off, None, true), Some(1));
        assert_eq!(step(&off, Some(1), true), Some(2));
        assert_eq!(step(&off, Some(2), true), Some(1));
        assert_eq!(step(&off, None, false), Some(2));
        assert_eq!(step(&off, Some(1), false), Some(2));
        assert_eq!(step(&[true, true], None, true), None);
        assert_eq!(step(&[], None, true), None);
    }
}
