//! A button with a list that opens next to it and stays inside the window.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    Anchor, AnyElement, App, Bounds, Context, ElementId, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, Point, RenderOnce, Role, ScrollHandle, SharedString,
    Size, StatefulInteractiveElement, Styled, Subscription, Toggled, Window, anchored,
    base::{A11yDisabledExt, TestSupportExt},
    canvas,
    component::scroll::{Scrollbar, ScrollbarHandle, ScrollbarMode, ScrollbarThumbStyle},
    deferred, div, point,
    prelude::FluentBuilder,
    px,
};

use super::{Button, Edge, Icon, control::DISABLED, cut, icon, motion, theme, tooltip::tooltip_aside};
use crate::title_bar;

/// Between the edge of the window and a menu.
const EDGE: Pixels = px(8.);
/// Between the items and the edge of their menu. The scrollbar fits in it.
const PAD: Pixels = px(5.);

type Select = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct MenuItem {
    name: SharedString,
    detail: Option<SharedString>,
    group: Option<SharedString>,
    lead: Option<AnyElement>,
    checked: Option<bool>,
    disabled: Option<SharedString>,
    fixed: bool,
    select: Select,
}

impl MenuItem {
    pub fn new(name: impl Into<SharedString>, select: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self {
            name: name.into(),
            detail: None,
            group: None,
            lead: None,
            checked: None,
            disabled: None,
            fixed: false,
            select: Rc::new(select),
        }
    }

    /// A second line in quiet text.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// What it belongs to, named once above the items that follow each other in it.
    pub fn group(mut self, group: impl Into<SharedString>) -> Self {
        self.group = Some(group.into());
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

    /// Stays in view below the others when those scroll. Only for the last items.
    pub fn fixed(mut self) -> Self {
        self.fixed = true;
        self
    }
}

type Above = Box<dyn Fn() -> Bounds<Pixels>>;
type Items = Box<dyn Fn(&mut Window, &mut App) -> Vec<MenuItem>>;

#[derive(IntoElement)]
pub struct Menu {
    id: ElementId,
    button: Button,
    width: Pixels,
    above: Option<Above>,
    items: Items,
}

impl Menu {
    /// `items` is asked for while the menu is open.
    pub fn new(
        id: impl Into<ElementId>,
        button: Button,
        items: impl Fn(&mut Window, &mut App) -> Vec<MenuItem> + 'static,
    ) -> Self {
        Self { id: id.into(), button, width: px(250.), above: None, items: Box::new(items) }
    }

    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    /// Opens above `what` the button is in and level with its right edge, instead of below the button.
    pub fn above(mut self, what: impl Fn() -> Bounds<Pixels> + 'static) -> Self {
        self.above = Some(Box::new(what));
        self
    }
}

/// The list of a menu: open or not, and where. Use it without a [`Menu`] for a right click.
pub struct Popup {
    open: bool,
    /// The item the arrow keys or the pointer are at: its place and its name, as the list can change meanwhile.
    at: Option<(usize, SharedString)>,
    /// What gets the focus back.
    from: FocusHandle,
    list: FocusHandle,
    scroll: ScrollHandle,
    /// It just opened, so the chosen item still has to come into view.
    fresh: Cell<bool>,
    /// What it opens beside: a button, or the point of a click.
    place: Rc<Cell<Bounds<Pixels>>>,
    _blur: [Subscription; 2],
}

impl Popup {
    /// `from` gets the focus when it closes.
    pub fn new(from: FocusHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = cx.focus_handle();
        let list_left = cx.on_blur(&list, window, |this, window, cx| {
            // A press on the button is followed by the click that closes it.
            if !this.from.is_focused(window) {
                this.close_later(window, cx);
            }
        });
        // The button keeps the focus when the pointer is let go beside it after a press.
        let from_left = cx.on_blur(&from, window, |this, window, cx| {
            if this.open && !this.list.is_focused(window) {
                this.close_later(window, cx);
            }
        });
        Self {
            open: false,
            at: None,
            from,
            list,
            scroll: ScrollHandle::new(),
            fresh: Cell::default(),
            place: Rc::default(),
            _blur: [list_left, from_left],
        }
    }

    fn close_later(&self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity();
        window.defer(cx, move |window, cx| set(&this, false, window, cx));
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens it beside `place`, or closes it when it is open there.
    pub fn toggle(this: &Entity<Self>, place: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let (open, before) = (this.read(cx).open, this.read(cx).place.replace(place));
        set(this, !open || before != place, window, cx);
    }

    pub fn close(this: &Entity<Self>, window: &mut Window, cx: &mut App) {
        set(this, false, window, cx);
    }

    /// Draw it in the view that keeps it, and observe it there. `items` is asked for while it is open.
    pub fn draw(
        this: &Entity<Self>,
        width: Pixels,
        items: impl FnOnce(&mut Window, &mut App) -> Vec<MenuItem>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let open = this.read(cx).open;
        give_back(this, window, cx);
        open.then(|| {
            let items = items(window, cx);
            panel(this, items, width, None, window, cx)
        })
    }
}

/// A dialog that closed the menu gives the focus back to a list that is gone.
fn give_back(state: &Entity<Popup>, window: &mut Window, cx: &mut App) {
    let Popup { open, list, from, .. } = state.read(cx);
    if !open && list.is_focused(window) {
        let from = from.clone();
        window.defer(cx, move |window, cx| from.focus(window, cx));
    }
}

fn set(state: &Entity<Popup>, open: bool, window: &mut Window, cx: &mut App) {
    state.update(cx, |state, cx| {
        if state.open == open {
            return;
        }
        state.open = open;
        state.fresh.set(open);
        state.at = None;
        cx.notify();
        if open {
            state.list.clone().focus(window, cx);
        } else if state.list.is_focused(window) {
            state.from.clone().focus(window, cx);
        }
    });
}

/// Where that item is now, if it is still there.
fn find(names: &[SharedString], at: &(usize, SharedString)) -> Option<usize> {
    let (index, name) = at;
    if names.get(*index) == Some(name) { Some(*index) } else { names.iter().position(|other| other == name) }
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
        let state = window.use_keyed_state(self.id.clone(), cx, |window, cx| {
            let button = cx.focus_handle();
            Popup::new(button, window, cx)
        });
        let (open, button, place) = {
            let state = state.read(cx);
            (state.open, state.from.clone(), state.place.clone())
        };
        give_back(&state, window, cx);
        let shrinks = self.button.shrinks();
        let above = self.above.map(|above| above());
        let panel = open.then(|| panel(&state, (self.items)(window, cx), self.width, above, window, cx));
        let (moved, escape) = (state.downgrade(), state.clone());
        let button = self.button.track_focus(&button).opens(open).on_click(move |_, window, cx| {
            let open = state.read(cx).open;
            set(&state, !open, window, cx);
        });
        div()
            .id(self.id)
            .relative()
            .map(|menu| if shrinks { menu.min_w_0() } else { menu.flex_none() })
            // The list takes its own keys; this is for the button that kept the focus.
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && escape.read(cx).open {
                    cx.stop_propagation();
                    set(&escape, false, window, cx);
                }
            })
            .child(
                canvas(
                    move |bounds, _, cx| {
                        // The list was placed with the bounds of the frame before.
                        if place.replace(bounds) != bounds && open {
                            cx.defer(move |cx| drop(moved.update(cx, |_, cx| cx.notify())));
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(button)
            .children(panel)
    }
}

/// The scrollbar of a menu stands beside the items and keeps off the round corners.
#[derive(Clone)]
struct Beside {
    scroll: ScrollHandle,
    corner: Pixels,
}

impl ScrollbarHandle for Beside {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        let items = self.scroll.bounds();
        Bounds::from_corners(
            items.origin + point(px(0.), self.corner),
            items.bottom_right() + point(PAD, -self.corner),
        )
    }

    fn offset(&self) -> Point<Pixels> {
        self.scroll.offset()
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.scroll.set_offset(offset);
    }

    fn content_size(&self) -> Size<Pixels> {
        self.viewport_bounds().size + self.scroll.max_offset().into()
    }
}

fn panel(
    state: &Entity<Popup>,
    items: Vec<MenuItem>,
    width: Pixels,
    above: Option<Bounds<Pixels>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Popup { at, list, scroll, place, fresh, .. } = state.read(cx);
    if fresh.take()
        && let Some(chosen) = items.iter().position(|item| item.checked == Some(true) && !item.fixed)
    {
        scroll.scroll_to_item(chosen);
    }
    let names: Vec<SharedString> = items.iter().map(|item| item.name.clone()).collect();
    let at = at.as_ref().and_then(|at| find(&names, at));
    let (list, scroll, place) = (list.clone(), scroll.clone(), place.get());
    let off: Vec<bool> = items.iter().map(|item| item.disabled.is_some()).collect();
    let selects: Vec<Select> = items.iter().map(|item| item.select.clone()).collect();
    let count = items.len();
    let moving = items.iter().position(|item| item.fixed).unwrap_or(count);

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
                    .find(|index| !off[*index] && names[*index].to_lowercase().starts_with(letter)),
            };
            cx.stop_propagation();
            if let Some(to) = to {
                if to < moving {
                    scroll.scroll_to_item(to);
                }
                state.update(cx, |state, cx| {
                    state.at = Some((to, names[to].clone()));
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
    let look = Look {
        strong: items.iter().any(|item| item.detail.is_some()),
        tight: items.iter().any(|item| item.group.is_some()),
    };
    let mut group = None;
    let mut rows: Vec<_> = items
        .into_iter()
        .enumerate()
        .map(|(index, item)| {
            let new = item.group.clone().filter(|_| item.group != group);
            group = item.group.clone();
            // In one box, so that the name of the group comes into view with its first item.
            div()
                .flex_none()
                .children(new.map(|name| heading(name, index, cx)))
                .child(row(state, index, count, at, item, look, cx))
        })
        .collect();
    let fixed = rows.split_off(moving);
    let window_size = window.viewport_size();
    // Right at the point of a click, a little below a button.
    let gap = if place.size.height > px(0.) { px(6.) } else { px(0.) };
    let height = match above {
        // Never over the buttons of the window.
        Some(what) => (what.top() - EDGE - title_bar::HEIGHT).floor().clamp(px(80.), px(340.)),
        // It goes above the button when it does not fit below and there is more room there.
        None => (window_size.height - place.bottom()).max(place.top()).floor() - gap - EDGE,
    };
    let theme = theme(cx);
    let border = if theme.dark { theme.input } else { theme.border };
    let bar = Beside { scroll: scroll.clone(), corner: (theme.radius_large - PAD).max(px(0.)) };
    // Always there when it scrolls: a list that is cut off between two items looks complete.
    let bar = Scrollbar::vertical(&bar).mode(ScrollbarMode::Always).styles(|styles| {
        let thin = |thumb: ScrollbarThumbStyle| thumb.width(px(3.)).inset(px(1.));
        styles.track(|track| track.width(PAD)).thumb(thin).thumb_hover(thin).thumb_active(thin)
    });
    let rows = div()
        .id("items")
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .children(rows);
    let rows = div()
        .relative()
        .min_h_0()
        .flex()
        .flex_col()
        .child(rows)
        .child(
            // Just outside the items, not over the tint of the first or last one.
            div()
                .absolute()
                .inset_0()
                .top(px(-1.))
                .bottom(px(-1.))
                .child(cut(&scroll, Edge::Top, border))
                .child(cut(&scroll, Edge::Bottom, border)),
        )
        .child(div().absolute().inset_0().child(bar));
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
        .w(width.min(window_size.width - EDGE * 2.))
        .max_h(height)
        .p(PAD)
        .rounded(theme.radius_large)
        .border_1()
        .border_color(border)
        .bg(theme.popover)
        .shadow(theme.shadow.to_vec())
        .font_family(theme.sans.clone())
        .text_size(px(14.))
        .text_color(theme.foreground)
        .child(rows)
        .children(fixed);
    let list = motion::rise(list, "open");
    let placed = match above {
        Some(what) => {
            let beside = anchored().attach(what, Anchor::TopRight).anchor(Anchor::BottomRight);
            beside.offset(point(px(0.), -EDGE)).child(list)
        }
        None => {
            let beside = anchored().attach(place, Anchor::BottomLeft).anchor(Anchor::TopLeft);
            // The free edge counts when it looks for the side where the list fits.
            beside.offset(point(px(0.), gap - EDGE)).child(div().py(EDGE).child(list))
        }
    };
    let placed = placed.snap_to_window_with_margin(EDGE);
    deferred(placed).with_priority(1).into_any_element()
}

/// What the lines of one menu share.
#[derive(Clone, Copy)]
struct Look {
    /// Names stand out from the quiet line below some of them.
    strong: bool,
    /// The list is long and has groups.
    tight: bool,
}

fn heading(name: SharedString, index: usize, cx: &App) -> impl IntoElement + use<> {
    div()
        .id(("group", index))
        .test_support()
        .role(Role::Label)
        .aria_label(name.clone())
        .pt(px(if index == 0 { 4. } else { 9. }))
        .pb(px(3.))
        .px(px(10.))
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(theme(cx).faint)
        .truncate()
        .child(name)
}

fn row(
    state: &Entity<Popup>,
    index: usize,
    count: usize,
    at: Option<usize>,
    item: MenuItem,
    look: Look,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let (over, choose) = (state.clone(), state.clone());
    let (select, name) = (item.select, item.name.clone());
    let disabled = item.disabled.is_some();
    div()
        .id(("item", index))
        .test_support()
        .role(if item.checked.is_some() { Role::MenuItemRadio } else { Role::MenuItem })
        .aria_label(item.name.clone())
        .when_some(item.detail.clone().or(item.group), |row, more| row.aria_description(more))
        .when_some(item.checked, |row, checked| {
            // Windows reads the choice from `toggled`, other systems from `selected`.
            row.aria_selected(checked).aria_toggled(if checked { Toggled::True } else { Toggled::False })
        })
        .aria_position_in_set(index + 1)
        .aria_size_of_set(count)
        .when(at == Some(index), |row| row.aria_active_descendant().bg(theme.menu_hover))
        .relative()
        .flex_none()
        .flex()
        .gap(px(11.))
        .px(px(10.))
        .map(|row| if look.tight { row.h(px(32.)).items_center() } else { row.py(px(8.)) })
        .rounded(theme.radius_small)
        .line_height(px(21.))
        .when_some(item.lead, |row, lead| {
            let slot = div().flex_none().w(px(16.)).h(px(21.)).flex().items_center().justify_center();
            row.child(slot.child(lead))
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .when(look.strong, |name| name.font_weight(FontWeight::MEDIUM))
                        .child(item.name.clone()),
                )
                .when_some(item.detail, |text, detail| {
                    text.child(
                        div().text_size(px(13.)).line_height(px(18.)).text_color(theme.muted).child(detail),
                    )
                }),
        )
        .when(item.checked == Some(true), |row| {
            let slot = div().flex_none().h(px(21.)).flex().items_center();
            row.child(slot.child(icon(Icon::Check).text_color(theme.foreground)))
        })
        .map(|row| match item.disabled {
            Some(why) => tooltip_aside(row.opacity(DISABLED), why),
            None => row
                .on_mouse_move(move |_, _, cx| {
                    over.update(cx, |state, cx| {
                        let here = Some((index, name.clone()));
                        if state.at != here {
                            state.at = here;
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
