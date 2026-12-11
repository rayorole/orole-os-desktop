//! The setting `companion.ui`.

use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

use crate::{ui::Mode, window_state::Place};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UiSettings {
    /// The name of a ready theme.
    pub theme: String,
    /// `light`, `dark`, or `windows`. See [`Self::mode`].
    mode: String,
    #[serde(deserialize_with = "or_default", skip_serializing_if = "Option::is_none")]
    sidebar_width: Option<u16>,
    #[serde(deserialize_with = "or_default", skip_serializing_if = "std::ops::Not::not")]
    pub sidebar_hidden: bool,
    #[serde(deserialize_with = "or_default", skip_serializing_if = "HomeScene::is_default")]
    pub home_scene: HomeScene,
    /// The bot that got the last message from Home.
    #[serde(deserialize_with = "or_default", skip_serializing_if = "String::is_empty")]
    pub last_bot: String,
    /// The project of the last code task from Home.
    #[serde(deserialize_with = "or_default", skip_serializing_if = "String::is_empty")]
    pub last_project: String,
    /// Where the window was when it was last moved, resized or closed.
    #[serde(deserialize_with = "or_default", skip_serializing_if = "Option::is_none")]
    pub window: Option<Place>,
    /// Written by a newer version.
    #[serde(flatten)]
    other: Map<String, Value>,
}

/// How the companion on Home is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HomeScene {
    #[default]
    Alive,
    /// One frame that does not move.
    Still,
    /// Only the logo.
    Off,
}

impl HomeScene {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// One value that cannot be read does not spoil the others.
fn or_default<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(from: D) -> Result<T, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(from)?).unwrap_or_default())
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            theme: "Companion".into(),
            mode: "windows".into(),
            sidebar_width: None,
            sidebar_hidden: false,
            home_scene: HomeScene::default(),
            last_bot: String::new(),
            last_project: String::new(),
            window: None,
            other: Map::new(),
        }
    }
}

impl UiSettings {
    pub const KEY: &str = "companion.ui";
    /// How wide the sidebar is at first.
    pub const SIDEBAR: f32 = 240.;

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

    /// The smallest window still has room for a page beside the widest sidebar.
    pub fn fit_sidebar(width: f32) -> f32 {
        width.round().clamp(200., 400.)
    }

    /// In pixels.
    pub fn sidebar_width(&self) -> f32 {
        Self::fit_sidebar(self.sidebar_width.map_or(Self::SIDEBAR, f32::from))
    }

    pub fn set_sidebar_width(&mut self, width: f32) {
        let width = Self::fit_sidebar(width);
        self.sidebar_width = (width != Self::SIDEBAR).then_some(width as u16);
    }

    /// The Companion theme when the name is not known.
    pub fn theme(&self) -> companion_theme::Theme {
        let ready = companion_theme::ready();
        let css = ready.iter().find(|(name, _)| *name == self.theme).map(|(_, css)| *css);
        css.map(|css| companion_theme::parse(css).theme).unwrap_or_default()
    }
}
