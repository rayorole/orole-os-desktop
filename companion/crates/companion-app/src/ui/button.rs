use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled,
    StyledText, Window,
    base::{A11yDisabledExt, TestSupportExt},
    div,
    prelude::FluentBuilder,
    px,
};

use super::{
    Icon,
    control::{self, DISABLED},
    icon, motion, theme, tooltip,
    tooltip::tooltip_if_cut,
};

/// A chip is never wider than this.
const CHIP: Pixels = px(240.);
/// So many letters are never cut to make room for other chips.
const SHORT: usize = 20;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Main,
    Plain,
    Quiet,
    Risk,
    Chip,
    Icon,
    Round,
}

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    kind: Kind,
    name: SharedString,
    spoken: Option<SharedString>,
    lead: Option<AnyElement>,
    icon: Option<Icon>,
    opens: Option<bool>,
    small: bool,
    in_row: bool,
    disabled: bool,
    hint: Option<SharedString>,
    focus: Option<FocusHandle>,
    click: Option<Click>,
}

impl Button {
    fn new(kind: Kind, id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            kind,
            name: name.into(),
            spoken: None,
            lead: None,
            icon: None,
            opens: None,
            small: false,
            in_row: false,
            disabled: false,
            hint: None,
            focus: None,
            click: None,
        }
    }

    /// The one thing to do here.
    pub fn main(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self::new(Kind::Main, id, name)
    }

    /// With a border, next to a main button or alone in a line of settings.
    pub fn plain(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self::new(Kind::Plain, id, name)
    }

    pub fn quiet(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self::new(Kind::Quiet, id, name)
    }

    /// For what cannot be taken back.
    pub fn risk(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self::new(Kind::Risk, id, name)
    }

    /// Shows a choice and opens its [`super::Menu`]. A long name is cut, and then shown on hover.
    pub fn chip(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self::new(Kind::Chip, id, name)
    }

    /// Read out instead of the name, when that says too little without what is around it.
    pub fn spoken(mut self, name: impl Into<SharedString>) -> Self {
        self.spoken = Some(name.into());
        self
    }

    /// Only an icon. `name` is read out and shown on hover.
    pub fn icon(id: impl Into<ElementId>, icon: Icon, name: impl Into<SharedString>) -> Self {
        Self::new(Kind::Icon, id, name).with_icon(icon)
    }

    /// The filled circle in the message box.
    pub fn round(id: impl Into<ElementId>, icon: Icon, name: impl Into<SharedString>) -> Self {
        Self::new(Kind::Round, id, name).with_icon(icon)
    }

    pub fn with_icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Before the text, such as the shape of a bot.
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }

    /// 26 px instead of 30, for the line under a message box and the head of a section.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Inside a row that keeps its own hover. The keyboard does the same from the row, not from here.
    pub fn in_row(mut self) -> Self {
        self.in_row = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Shown on hover. Use it to say why the button is disabled.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn on_click(mut self, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.click = Some(Box::new(click));
        self
    }

    pub(super) fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// Says whether what this button opens is open now.
    pub fn opens(mut self, open: bool) -> Self {
        self.opens = Some(open);
        self
    }

    /// Whether it gets narrower when there is no room.
    pub(super) fn shrinks(&self) -> bool {
        self.kind == Kind::Chip && self.name.chars().count() > SHORT
    }

    fn height(&self) -> Pixels {
        px(match (self.kind, self.small) {
            (Kind::Round, _) => 32.,
            (Kind::Icon, false) => 28.,
            (_, true) => 26.,
            _ => 30.,
        })
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.focus.clone().unwrap_or_else(|| control::focus_of(&self.id, window, cx));
        let height = self.height();
        let theme = theme(cx);
        let only_icon = matches!(self.kind, Kind::Icon | Kind::Round);
        let border = self.kind == Kind::Plain;
        let radius = match self.kind {
            Kind::Quiet | Kind::Icon => theme.radius_small,
            _ => height / 2.,
        };
        let pad = px(match self.kind {
            Kind::Main | Kind::Risk => 13.,
            Kind::Plain => 12.,
            Kind::Quiet => 10.,
            Kind::Chip if self.small => 8.,
            Kind::Chip => 9.,
            Kind::Icon | Kind::Round => 0.,
        });
        let clear = theme.background.opacity(0.);
        // The fill and the text at rest, the same under the pointer, and the fill while pressed.
        let (rest, over, down) = match self.kind {
            Kind::Main | Kind::Round => (
                (theme.primary, theme.primary_foreground),
                (theme.primary_hover, theme.primary_foreground),
                theme.primary_hover,
            ),
            Kind::Risk => (
                (theme.destructive, theme.background),
                (theme.destructive_hover, theme.background),
                theme.destructive_hover,
            ),
            Kind::Plain => ((clear, theme.foreground), (theme.accent, theme.foreground), theme.selected),
            Kind::Quiet | Kind::Chip | Kind::Icon => {
                ((clear, theme.muted), (theme.accent, theme.foreground), theme.selected)
            }
        };
        let open = self.opens == Some(true);
        let group: SharedString = format!("button-{}", self.id).into();
        // An icon does not take the colour of the text around it.
        let picture = |shape: Icon, size: f32| {
            icon(shape)
                .size(px(size))
                .text_color(if open { over.1 } else { rest.1 })
                .when(!self.disabled, |icon| {
                    icon.group_hover(group.clone(), |style| style.text_color(over.1))
                })
        };
        let icon_size = if self.kind == Kind::Chip { 14. } else { 16. };
        let (chip, shrinks) = (self.kind == Kind::Chip, self.shrinks());
        let text = StyledText::new(self.name.clone());
        let cut = (chip && self.hint.is_none() && !open).then(|| (self.name.clone(), text.layout().clone()));
        let hint = self.hint.or_else(|| (only_icon && !open).then(|| self.name.clone()));
        let ring = control::ring(&focus, radius, border, window, cx);

        div()
            .id(self.id)
            .group(group.clone())
            .test_support()
            .role(Role::Button)
            .aria_label(self.spoken.unwrap_or_else(|| self.name.clone()))
            .when_some(self.opens, |button, open| button.aria_expanded(open))
            .relative()
            .when(chip, |button| button.max_w(CHIP))
            .map(|button| if shrinks { button.min_w_0() } else { button.flex_none() })
            .flex()
            .items_center()
            .justify_center()
            .gap(px(if chip { 6. } else { 7. }))
            .h(height)
            .when(only_icon, |button| button.w(height))
            .px(pad)
            .rounded(radius)
            .when(border, |button| button.border_1().border_color(theme.input))
            .bg(if open { over.0 } else { rest.0 })
            .text_color(if open { over.1 } else { rest.1 })
            .when(self.small, |button| button.text_size(px(13.)))
            .when(matches!(self.kind, Kind::Main | Kind::Risk), |button| {
                button.font_weight(FontWeight::MEDIUM)
            })
            .whitespace_nowrap()
            .map(|button| {
                if self.in_row {
                    return button.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
                }
                // What lies under it is not hovered or pressed too.
                button.block_mouse_except_scroll()
            })
            .children(self.lead)
            .children(self.icon.map(|shape| picture(shape, icon_size)))
            .when(!only_icon, |button| button.child(div().min_w_0().truncate().child(text)))
            .when(chip && self.opens.is_some(), |button| button.child(picture(Icon::Down, 12.)))
            .children(ring)
            .when_some(hint, tooltip)
            .when_some(cut, |button, (name, text)| tooltip_if_cut(button, name, text))
            // Also when it is off: GPUI forgets to look whether the pointer left a button without a hover style.
            .hover(|style| if self.disabled { style } else { style.bg(over.0).text_color(over.1) })
            .map(|button| {
                if self.disabled {
                    return button.opacity(DISABLED);
                }
                button
                    .when(!self.in_row, |button| button.track_focus(&focus.tab_stop(true)))
                    .active(|style| motion::press(style.bg(down).text_color(over.1)))
                    .when_some(self.click, |button, click| button.on_click(click))
            })
            .a11y_disabled(self.disabled)
    }
}
