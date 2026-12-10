//! Settings shared with Orole OS (`settings.*`). They hold personal data, such as a phone number: never log them.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::{
    Empty,
    agents::PermissionMode,
    chat::{BotTasks, ToolAccess},
};

pub type Settings = BTreeMap<String, Value>;

wire! {
    struct Setting { key: String, value: Value, }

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
