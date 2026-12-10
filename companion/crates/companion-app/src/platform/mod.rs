//! What GPUI does not tell or do on Windows.

mod windows;

pub use windows::{follow_windows, paint_frame, seen};

/// How much of the window the owner can see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// It is the window being used.
    Front,
    /// Another window is being used, but some of this one shows.
    Visible,
    /// Minimised, covered or on another desktop.
    Hidden,
}
