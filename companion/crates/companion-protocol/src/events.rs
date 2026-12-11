use serde_json::Value;

use crate::{Id, agents, automations, chat, llm, notifications, policy, projects, sandbox, settings};

macro_rules! events {
    ($($variant:ident $topic:literal $data:ty,)*) => {
        /// What the daemon tells every connected app.
        #[derive(Clone, Debug, PartialEq)]
        pub enum DaemonEvent {
            $($variant($data),)*
            /// A topic Companion does not use.
            Unknown { topic: String },
        }

        impl DaemonEvent {
            /// Takes the data of [`Incoming::Event`](crate::Incoming::Event), so that no text is read twice.
            pub fn parse(topic: &str, data: Value) -> Result<Self, serde_json::Error> {
                match topic {
                    $($topic => serde_json::from_value(data).map(Self::$variant),)*
                    _ => Ok(Self::Unknown { topic: topic.into() }),
                }
            }
        }
    };
}

events! {
    ChatMessage "chat.message" Box<chat::Message>,
    ChatDelta "chat.message.delta" chat::MessageDelta,
    ChatRun "chat.run" chat::RunState,
    ChatBot "chat.bot" chat::BotChange,
    ChatMemory "chat.memory" chat::MemoryChange,
    CallMessage "chat.call.message" Box<chat::Message>,
    CallDelta "chat.call.delta" chat::MessageDelta,
    AgentUpdated "agents.updated" Box<agents::Session>,
    AgentDelta "agents.delta" Box<agents::SessionDelta>,
    AgentEvent "agents.event" Box<agents::Event>,
    AgentRemoved "agents.removed" Id,
    ProjectsChanged "projects.changed" projects::ProjectRef,
    WorktreesChanged "worktrees.changed" projects::ProjectRef,
    PolicyPending "policy.pending" policy::PendingItems,
    PolicyResolved "policy.resolved" Id,
    SettingsChanged "settings.changed" settings::Setting,
    LlmChanged "llm.changed" llm::Change,
    NotificationsChanged "notifications.changed" Box<notifications::Change>,
    AutomationRun "automations.run" Box<automations::Run>,
    SandboxStatus "sandbox.status" sandbox::Status,
    SandboxHandoff "sandbox.handoff" sandbox::Handoff,
}
