//! A line in the sidebar, and the mark of the selected one that glides between them.

use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Pixels, Point, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, StyledText, Window,
    base::TestSupportExt, div, prelude::FluentBuilder, px,
};

use super::{
    control, motion, theme,
    tooltip::{Place, tooltip_if_cut_in, watch},
};

pub const ROW_HEIGHT: Pixels = px(31.);

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type OpenMenu = Box<dyn Fn(&Point<Pixels>, &mut Window, &mut App)>;
type Over = Box<dyn Fn(&bool, &mut Window, &mut App)>;

/// A row of a list that has the focus itself.
struct Listed {
    ring: bool,
    place: usize,
    of: usize,
}

#[derive(IntoElement)]
pub struct Row {
    id: ElementId,
    name: SharedString,
    state: Option<SharedString>,
    lead: Option<AnyElement>,
    trail: Option<AnyElement>,
    selected: bool,
    strong: bool,
    bold: bool,
    lit: bool,
    listed: Option<Listed>,
    click: Option<Click>,
    menu: Option<OpenMenu>,
    over: Option<Over>,
}

impl Row {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            state: None,
            lead: None,
            trail: None,
            selected: false,
            strong: false,
            bold: false,
            lit: false,
            listed: None,
            click: None,
            menu: None,
            over: None,
        }
    }

    /// An icon, a shape or a mark, centred in 16 px.
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }

    /// A mark at the end. A long name is cut, the mark never is.
    pub fn trail(mut self, trail: impl IntoElement) -> Self {
        self.trail = Some(trail.into_any_element());
        self
    }

    /// What the mark means, read out after the name.
    pub fn state(mut self, state: impl Into<SharedString>) -> Self {
        self.state = Some(state.into());
        self
    }

    /// Draw a [`Glide`] under the rows: the row does not fill itself.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// The name in the full text colour, as bots have.
    pub fn strong(mut self) -> Self {
        self.strong = true;
        self
    }

    /// Something in it was not read yet.
    pub fn unread(mut self, unread: bool) -> Self {
        self.bold = unread;
        self
    }

    /// As under the pointer, while its menu is open.
    pub fn lit(mut self, lit: bool) -> Self {
        self.lit = lit;
        self
    }

    /// The list around it has the focus and takes the keys. `ring` is whether they are at this row, the one at `place`
    /// (from 0) `of` so many.
    pub fn listed(mut self, ring: bool, place: usize, of: usize) -> Self {
        self.listed = Some(Listed { ring, place, of });
        self
    }

    /// A right click, with its point.
    pub fn on_menu(mut self, menu: impl Fn(&Point<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.menu = Some(Box::new(menu));
        self
    }

    pub fn on_hover(mut self, over: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.over = Some(Box::new(over));
        self
    }

    pub fn on_click(mut self, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.click = Some(Box::new(click));
        self
    }
}

impl RenderOnce for Row {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.listed.is_none().then(|| control::focus_of(&self.id, window, cx));
        let theme = theme(cx);
        let radius = theme.radius_small;
        let ring = match (&focus, &self.listed) {
            (Some(focus), _) => control::ring(focus, radius, false, window, cx),
            (None, Some(Listed { ring: true, .. })) => Some(control::ring_around(radius, false, cx)),
            _ => None,
        };
        let (hover, down, text) = (theme.row_hover, theme.selected, theme.foreground);
        let full = self.selected || self.strong || self.bold || self.lit;
        let (height, line_height) = lines_of(&self.name, window);
        let name = StyledText::new(self.name.clone());
        let (place, drawn, whole) = (Place::default(), name.layout().clone(), self.name.clone());
        let line = place.clone();
        let (selected, lit) = (self.selected, self.lit);

        div()
            .id(self.id)
            .test_support()
            .role(if focus.is_some() { Role::Button } else { Role::ListBoxOption })
            .aria_label(self.name)
            .when_some(self.state, |row, state| row.aria_description(state))
            .aria_selected(self.selected)
            .when_some(focus, |row, focus| row.track_focus(&focus.tab_stop(true)))
            .when_some(self.listed, |row, Listed { ring, place, of }| {
                row.aria_position_in_set(place + 1)
                    .aria_size_of_set(of)
                    .when(ring, |row| row.aria_active_descendant())
            })
            .relative()
            .flex()
            .items_center()
            .gap(px(9.))
            .w_full()
            .h(ROW_HEIGHT)
            .px(px(8.))
            .rounded(theme.radius_small)
            .text_color(if full { theme.foreground } else { theme.muted })
            .when(self.bold, |row| row.font_weight(FontWeight::MEDIUM))
            .when(self.lit && !self.selected, |row| row.bg(hover))
            // Also when selected: GPUI forgets to look whether the pointer left a row without a hover style.
            .hover(move |style| if selected { style } else { style.bg(hover).text_color(text) })
            .active(move |style| motion::press(style.bg(down)))
            .when_some(self.lead, |row, lead| {
                row.child(div().flex_none().size(px(16.)).flex().items_center().justify_center().child(lead))
            })
            .child(
                div()
                    .id("name")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .h(height)
                    .line_height(line_height)
                    .child(name)
                    .when(!lit, |name| tooltip_if_cut_in(name, line, whole, drawn)),
            )
            .when_some(self.trail, |row, trail| row.child(div().flex_none().child(trail)))
            .children(ring)
            .child(watch(&place))
            .when_some(self.over, |row, over| row.on_hover(over))
            .when_some(self.menu, |row, menu| {
                row.on_aux_click(move |event, window, cx| {
                    if event.is_right_click() {
                        menu(&event.position(), window, cx);
                    }
                })
            })
            .when_some(self.click, |row, click| row.on_click(click))
    }
}

/// The fill of the selected row. Put it first in the `relative` box that holds the rows.
#[derive(IntoElement)]
pub struct Glide {
    id: ElementId,
    top: Pixels,
    height: Pixels,
}

impl Glide {
    /// `top` is where the selected row is now; it moves there from where it was.
    pub fn new(id: impl Into<ElementId>, top: Pixels, height: Pixels) -> Self {
        Self { id: id.into(), top, height }
    }
}

impl RenderOnce for Glide {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = theme(cx);
        let fill =
            div().absolute().left_0().right_0().h(self.height).rounded(theme.radius_small).bg(theme.selected);
        motion::spring(fill, self.id, self.top.into(), |fill, top| fill.top(px(top)))
    }
}

/// How far a fallback font, such as the one for emoji, moves the baseline down: GPUI centres the tallest font of a
/// line in it.
fn sunk(line: (Pixels, Pixels), plain: (Pixels, Pixels)) -> Pixels {
    let ((ascent, descent), (plain_ascent, plain_descent)) = (line, plain);
    ((ascent - plain_ascent) - (descent - plain_descent)) / 2.
}

/// The height of the name, and a line height that puts its baseline where a name without a fallback font has it.
fn lines_of(name: &SharedString, window: &Window) -> (Pixels, Pixels) {
    let style = window.text_style();
    let (size, height) =
        (style.font_size.to_pixels(window.rem_size()), style.line_height_in_pixels(window.rem_size()));
    let system = window.text_system();
    let line = system.layout_line(name.as_ref(), size, &[style.to_run(name.len())], None);
    let plain = system.layout_line("x", size, &[style.to_run(1)], None);
    (height, height - sunk((line.ascent, line.descent), (plain.ascent, plain.descent)) * 2.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taller_fallback_font_is_lifted_back_to_the_line_of_the_others() {
        let plain = (px(14.21), px(4.41));
        assert_eq!(sunk(plain, plain), px(0.));
        assert_eq!(sunk((px(15.21), px(4.41)), plain), px(0.5));
        assert_eq!(sunk((px(15.21), px(5.41)), plain), px(0.), "a deeper descent centres it again");
    }
}
