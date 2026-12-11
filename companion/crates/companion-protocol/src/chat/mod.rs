//! Bots, their conversations and their memory (`chat.*`).

pub mod ui;

use serde_json::{Map, Value};

use crate::{Empty, Id, agents::PermissionMode};

text_enum! {
    enum Role { User "user", Assistant "assistant", System "system", }

    enum MessageStatus {
        Pending "pending",
        Running "running",
        Complete "complete",
        /// The service stopped while the answer was being written.
        Incomplete "incomplete",
        Error "error",
        Canceled "canceled",
    }

    enum PartKind {
        Text "text",
        Reasoning "reasoning",
        Tool "tool",
        Citation "citation",
        Attachment "attachment",
        Report "report",
        Delegation "delegation",
        Memory "memory",
        Notice "notice",
        Question "question",
        Ui "ui",
        Task "task",
        Call "call",
        Computer "computer",
    }

    enum PartStatus {
        None "",
        Running "running",
        Done "done",
        Error "error",
        Waiting "waiting",
        Completed "completed",
        Failed "failed",
    }

    enum BotAction { Saved "saved", Archived "archived", Restored "restored", Cleared "cleared", }

    /// What a bot may do through its tools without asking. Each level includes the ones before it.
    enum ToolAccess {
        /// For a bot: as in the settings for all bots.
        Default "",
        Ask "ask",
        Read "read",
        Write "write",
        All "all",
    }

    enum SendMode { Chat "", Research "research", }

    enum MemoryKind { Any "", Core "core", Fact "fact", }

    enum Trust { User "user", Bot "bot", Untrusted "untrusted", }

    enum ScopeKind { Bot "bot", User "user", Shared "shared", }

    enum KnowledgeStatus { Indexing "indexing", Ready "ready", Error "error", }

    enum ProposalStatus { Pending "pending", Approved "approved", Rejected "rejected", }
}

wire! {
    struct Bot {
        id: String,
        name: String,
        avatar: String,
        color: String,
        description: String,
        instructions: String,
        /// Empty for the default model.
        provider: String,
        model: String,
        reasoning: String,
        config: BotConfig,
        created_at: i64,
        updated_at: i64,
        /// Also true while a paused queue holds messages.
        running: bool,
    }
    omit {
        paused: bool,
        last_message: Option<MessagePreview>,
    }
    keep extra

    /// Creates a bot (empty id) or replaces all fields of one; start from [`Bot::input`] to change a bot.
    struct BotInput {
        id: String,
        name: String,
        avatar: String,
        color: String,
        description: String,
        instructions: String,
        provider: String,
        model: String,
        reasoning: String,
        config: BotConfig,
    }
    keep extra

    struct BotConfig {
        tools: Vec<BotTool>,
        mcp_servers: Vec<String>,
        skills: Vec<String>,
        memory: Vec<ScopeAccess>,
        limits: BotLimits,
    }
    omit {
        /// May ask every other bot.
        executive: bool,
        code_tasks: bool,
        /// Has its own virtual computer.
        computer: bool,
        tool_access: ToolAccess,
        tasks: BotTasks,
        jarvis: BotJarvis,
        /// Still learns what it is for.
        setup: bool,
        /// Only `chat.bots.pin` changes this.
        pinned: bool,
    }
    keep extra

    struct BotTool { id: String, }
    omit { params: Map<String, Value>, }
    keep extra

    struct ScopeAccess { scope: String, read: bool, write: bool, }
    keep extra

    /// Limits of one turn; 0 is the daemon's default.
    struct BotLimits { max_steps: i64, max_tool_calls: i64, }
    keep extra

    /// Defaults for the code tasks a bot starts. Empty for a bot: as in the settings. `auto`: the bot chooses.
    struct BotTasks {}
    omit { harness: String, model: String, reasoning: String, permission_mode: PermissionMode, }
    keep extra

    struct BotJarvis {}
    omit { enabled: bool, policy: String, voice_id: String, tts_model: String, }
    keep extra

    struct MessagePreview { role: Role, text: String, at: i64, }
    omit {
        /// A question nobody has answered yet.
        awaiting: bool,
    }

    struct BotExport { version: i64, bot: BotInput, }

    struct BotChange { id: String, action: BotAction, }

    struct PinRequest { id: String, pinned: bool, }

    struct Message {
        id: String,
        bot_id: String,
        seq: i64,
        role: Role,
        /// `user`, `bot:<id>`, `report:<bot>`, `task:<id>`, `automation:<id>`, `cue` or empty.
        author: String,
        parts: Vec<MsgPart>,
        status: MessageStatus,
        created_at: i64,
    }
    omit {
        usage: Option<MessageUsage>,
        error: String,
        model: String,
        finished_at: i64,
        /// Set on a message of a phone call.
        call_id: String,
    }

    /// One block of a message. Which fields are set depends on `kind`.
    struct MsgPart {
        #[serde(rename = "type")]
        kind: PartKind,
    }
    omit {
        text: String,
        id: String,
        /// The tool, the asked bot, the kind of a `ui` card, or a file name.
        name: String,
        status: PartStatus,
        summary: String,
        duration_ms: i64,
        bot_id: String,
        url: String,
        title: String,
        snippet: String,
        attachment_id: String,
        mime: String,
        size: i64,
        choices: Vec<Choice>,
        /// For the model only; never shown.
        hidden: bool,
        /// For a `ui` card: read it with [`ui::Card::parse`].
        spec: String,
    }

    struct Choice { label: String, }
    omit { description: String, }

    struct MessageUsage {}
    omit { input_tokens: Option<i64>, output_tokens: Option<i64>, cost_usd: Option<f64>, }

    /// Text added to one part of a message that is being written.
    struct MessageDelta {
        bot_id: String,
        message_id: String,
        part: usize,
        #[serde(rename = "type")]
        kind: PartKind,
        /// The length of the part before this text, in UTF-16 units.
        from: usize,
        text: String,
    }

    struct RunState { bot_id: String, running: bool, }
    omit { message_id: String, paused: bool, }

    struct MessagesRequest { bot_id: String, before_seq: i64, limit: i64, }

    /// Oldest message first.
    struct MessagePage { messages: Vec<Message>, has_more: bool, }

    struct SearchRequest { query: String, limit: i64, }
    omit {
        /// Empty for all bots.
        bot_id: String,
    }

    struct MessageHit {
        bot_id: String,
        message_id: String,
        seq: i64,
        role: Role,
        author: String,
        at: i64,
        snippet: String,
    }

    struct AroundRequest { bot_id: String, message_id: String, limit: i64, }

    /// Messages on both sides of one message, oldest first.
    struct MessageWindow { messages: Vec<Message>, has_more: bool, has_newer: bool, }

    struct SendRequest {
        bot_id: String,
        text: String,
        attachment_ids: Vec<String>,
        mode: SendMode,
        /// Sending the same nonce twice stores one message.
        client_nonce: String,
    }
    omit { mentions: Vec<String>, skills: Vec<String>, integrations: Vec<String>, }

    struct DraftRequest { draft_id: String, bot: BotInput, history: Vec<DraftTurn>, text: String, }

    struct DraftTurn { role: Role, text: String, }

    struct MessageRef { bot_id: String, message_id: String, }

    struct Attachment { id: String, name: String, mime: String, size: i64, }

    struct AttachmentData { id: String, name: String, mime: String, size: i64, data_base64: String, }

    struct AttachmentBegin { name: String, size: i64, }

    struct AttachmentChunk { id: String, seq: i64, data_base64: String, }

    struct MemoryScope {
        id: String,
        name: String,
        kind: ScopeKind,
        count: i64,
        used: i64,
        limit: i64,
    }
    omit { access: Option<ScopeAccess>, }

    struct MemoryEntry {
        id: String,
        scope: String,
        kind: MemoryKind,
        text: String,
        trust: Trust,
        author: String,
        /// Waits for approval.
        pending: bool,
        created_at: i64,
        updated_at: i64,
    }
    omit { source_msg_id: String, invalidated_at: i64, }

    struct MemoryListRequest {
        scope: String,
        kind: MemoryKind,
        include_pending: bool,
        include_invalidated: bool,
        query: String,
        limit: i64,
    }

    struct MemorySaveRequest { id: String, scope: String, kind: MemoryKind, text: String, }

    struct MemoryChange { scope: String, }

    struct ScopeCreateRequest { name: String, }

    struct Decision { id: String, approve: bool, }

    struct KnowledgeFile {
        id: String,
        name: String,
        mime: String,
        size: i64,
        bot_id: String,
        status: KnowledgeStatus,
        chunks: i64,
    }
    omit { error: String, }

    struct KnowledgeRef { bot_id: String, attachment_id: String, }

    struct SkillProposal {
        id: String,
        bot_id: String,
        name: String,
        description: String,
        body: String,
        status: ProposalStatus,
        created_at: i64,
    }

    /// Work a bot repeats and could do as an automation.
    struct AutomationSignal {
        bot_id: String,
        key: String,
        label: String,
        count: i64,
        days: i64,
        ready: bool,
        answered: bool,
        first_at: i64,
        last_at: i64,
    }

    struct SignalRef { bot_id: String, key: String, }

    struct ToolsRequest { provider: String, model: String, }

    struct ToolInfo { id: String, name: String, description: String, available: bool, }
    omit {
        /// Why it is not available.
        reason: String,
        /// What leaves this computer when the tool runs.
        egress: String,
    }
}

impl Bot {
    /// The part of the bot that can be saved.
    pub fn input(&self) -> BotInput {
        let bot = self.clone();
        BotInput {
            id: bot.id,
            name: bot.name,
            avatar: bot.avatar,
            color: bot.color,
            description: bot.description,
            instructions: bot.instructions,
            provider: bot.provider,
            model: bot.model,
            reasoning: bot.reasoning,
            config: bot.config,
            extra: bot.extra,
        }
    }
}

methods! {
    BotsList "chat.bots.list" Empty => [Bot];
    BotsGet "chat.bots.get" Id => Bot;
    BotsSave "chat.bots.save" BotInput => Bot;
    BotsPin "chat.bots.pin" PinRequest => Empty;
    BotsArchive "chat.bots.archive" Id => Empty;
    BotsArchived "chat.bots.archived" Empty => [Bot];
    BotsRestore "chat.bots.restore" Id => Bot;
    BotsExport "chat.bots.export" Id => BotExport;
    BotsImport "chat.bots.import" BotExport => Bot;

    MessagesList "chat.messages.list" MessagesRequest => MessagePage;
    MessagesSearch "chat.messages.search" SearchRequest => [MessageHit];
    MessagesAround "chat.messages.around" AroundRequest => MessageWindow;
    Send "chat.send" SendRequest => Message;
    DraftSend "chat.draft.send" DraftRequest => Message;
    Regenerate "chat.regenerate" MessageRef => Empty;
    Cancel "chat.cancel" Id => Empty;
    Clear "chat.clear" Id => Empty;
    QueueCancel "chat.queue.cancel" MessageRef => Empty;
    QueuePause "chat.queue.pause" Id => Empty;
    QueueResume "chat.queue.resume" Id => Empty;

    AttachmentsBegin "chat.attachments.begin" AttachmentBegin => Id;
    AttachmentsChunk "chat.attachments.chunk" AttachmentChunk => Empty;
    AttachmentsCommit "chat.attachments.commit" Id => Attachment;
    AttachmentsDiscard "chat.attachments.discard" Id => Empty;
    AttachmentsRead "chat.attachments.read" Id => AttachmentData;

    MemoryScopesList "chat.memory.scopes.list" Id => [MemoryScope];
    MemoryScopesCreate "chat.memory.scopes.create" ScopeCreateRequest => MemoryScope;
    MemoryScopesDelete "chat.memory.scopes.delete" Id => Empty;
    MemoryEntriesList "chat.memory.entries.list" MemoryListRequest => [MemoryEntry];
    MemoryEntriesSave "chat.memory.entries.save" MemorySaveRequest => MemoryEntry;
    MemoryEntriesDelete "chat.memory.entries.delete" Id => Empty;
    MemoryPendingResolve "chat.memory.pending.resolve" Decision => Empty;

    KnowledgeList "chat.knowledge.list" Id => [KnowledgeFile];
    KnowledgeAdd "chat.knowledge.add" KnowledgeRef => KnowledgeFile;
    KnowledgeRemove "chat.knowledge.remove" KnowledgeRef => Empty;

    SkillsPendingGet "chat.skills.pending.get" Id => SkillProposal;
    SkillsPendingResolve "chat.skills.pending.resolve" Decision => Empty;
    SignalsList "chat.signals.list" Id => [AutomationSignal];
    SignalsDelete "chat.signals.delete" SignalRef => Empty;
    ToolsList "chat.tools.list" ToolsRequest => [ToolInfo];
}
