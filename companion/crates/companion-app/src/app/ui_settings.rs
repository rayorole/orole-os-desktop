//! The setting `companion.ui`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ui::Mode;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiSettings {
    /// The name of a ready theme.
    pub theme: String,
    /// `light`, `dark`, or `windows`. See [`Self::mode`].
    mode: String,
    /// Written by a newer version.
    #[serde(flatten)]
    other: Map<String, Value>,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self { theme: "Companion".into(), mode: "windows".into(), other: Map::new() }
    }
}

impl UiSettings {
    pub const KEY: &str = "companion.ui";

    /// Anything that cannot be read is the default.
    pub fn read(value: Option<&Value>) -> Self {
        value.and_then(|value| Self::deserialize(value).ok()).unwrap_or_default()
    }

    pub fn mode(&self) -> Mode {
        match self.mode.as_str() {
            "light" => Mode::Light,
            "dark" => Mode::Dark,
            _ => Mode::Windows,
        }
    }

    /// The Companion theme when the name is not known.
    pub fn theme(&self) -> companion_theme::Theme {
        let ready = companion_theme::ready();
        let css = ready.iter().find(|(name, _)| *name == self.theme).map(|(_, css)| *css);
        css.map(|css| companion_theme::parse(css).theme).unwrap_or_default()
    }
}
