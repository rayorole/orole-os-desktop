//! The controls. Screens use these and the theme, never raw colours.

mod button;
mod choice;
pub(crate) mod control;
mod cut;
mod dialog;
mod field;
mod head;
mod icon;
mod logo;
mod mark;
mod menu;
mod message_box;
pub mod motion;
mod row;
mod shape;
mod switch;
mod theme;
mod tick;
mod toast;
mod tooltip;

pub use button::Button;
pub use choice::Choice;
pub use cut::{Edge, cut};
pub use dialog::Dialog;
pub use field::Field;
pub use head::Head;
pub use icon::{Icon, icon};
pub use logo::Logo;
pub use mark::{Mark, State};
pub use menu::{Menu, MenuItem, Popup};
pub use message_box::{Draft, DraftEvent, MessageBox};
pub use row::{Glide, ROW_HEIGHT, Row};
pub use shape::BotShape;
pub use switch::Switch;
pub use theme::{Mode, UiTheme, set_theme, theme};
pub use tick::Tick;
pub use toast::Toast;
pub use tooltip::tooltip;

use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div};

/// Call once, before the window opens.
pub fn init(cx: &mut App) {
    if let Err(error) = crate::assets::load_fonts(cx) {
        eprintln!("The fonts could not be loaded: {error}");
    }
    set_theme(&companion_theme::Theme::default(), false, cx);
    dialog::init(cx);
    toast::init(cx);
}

/// The dialog and the toast. The window's view draws them last.
pub fn layers(_: &mut Window, cx: &mut App) -> AnyElement {
    div().absolute().inset_0().child(toast::layer(cx)).child(dialog::layer(cx)).into_any_element()
}
