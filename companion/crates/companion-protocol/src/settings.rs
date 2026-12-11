//! Settings shared with Orole OS (`settings.*`). They hold personal data, such as a phone number: never log them.

use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    Empty,
    agents::PermissionMode,
    chat::{BotTasks, ToolAccess},
};

pub type Settings = BTreeMap<String, Value>;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setting {
    pub key: String,
    pub value: Value,
}

impl fmt::Debug for Setting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Setting").field("key", &self.key).finish_non_exhaustive()
    }
}

wire! {
    /// The value of the setting `agents`. Read it again before a save: Orole OS writes it too.
    struct AgentSettings {
        yolo_disabled: bool,
        ai_titles_disabled: bool,
        default_permission_mode: PermissionMode,
        bot_yolo: bool,
        bot_auto_approve: bool,
        bot_tool_access: ToolAccess,
        bot_tasks: BotTasks,
    }
    keep extra
}

methods! {
    List "settings.list" Empty => Settings;
    Set "settings.set" Setting => Empty;
}
