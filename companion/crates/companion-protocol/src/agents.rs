//! Code tasks and the agents that run them (`agents.*`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Empty, Id, Secret, Time};

text_enum! {
    enum Status {
        Idle "idle",
        Working "working",
        NeedsYou "needs-you",
        Done "done",
        Failed "failed",
        Stopped "stopped",
        /// The service ended while the task ran.
        Lost "lost",
    }

    enum Mode { Structured "structured", Terminal "terminal", Process "process", }

    enum PermissionMode { Default "", Manual "manual", Auto "auto", Yolo "yolo", Plan "plan", }

    enum ReviewState { None "", Approved "approved", SentBack "sent-back", Discarded "discarded", }

    enum ReviewDecision { Approve "approve", SendBack "send-back", Discard "discard", }

    enum CheckState { None "", Running "running", Passing "passing", Failing "failing", }

    enum QueueState {
        Queued "queued",
        Sending "sending",
        Paused "paused",
        /// The service ended while it was being sent.
        Uncertain "uncertain",
    }

    enum ToolStatus { Running "running", Ok "ok", Error "error", }

    enum Phase { None "", Commentary "commentary", FinalAnswer "final_answer", Plan "plan", }

    enum ContextKind { Used "used", Free "free", Buffer "buffer", Deferred "deferred", }

    enum FileStatus {
        Added "added",
        Deleted "deleted",
        Modified "modified",
        Renamed "renamed",
        Copied "copied",
    }

    enum LineKind { Same " ", Added "+", Removed "-", }
}

wire! {
    /// A task. The daemon calls it a session.
    struct Session {
        id: String,
        /// The agent: `claude`, `codex`, ...
        kind: String,
        machine: String,
        project: String,
        dir: String,
        branch: String,
        base_ref: String,
        worktree_owned: bool,
        model: String,
        title: String,
        task: String,
        mode: Mode,
        permission_mode: PermissionMode,
        pid: i64,
        status: Status,
        live: bool,
        followup: Followup,
        activity: String,
        tail: String,
        last_message: String,
        agent_session_id: String,
        terminal_id: String,
        transcript_ref: String,
        parent_id: String,
        pr_url: String,
        pr_number: i64,
        group: String,
        review: ReviewState,
        review_note: String,
        check_state: CheckState,
        check_command: String,
        check_output: String,
        files: i64,
        additions: i64,
        deletions: i64,
        turns: i64,
        prompts: i64,
        pending: Vec<PermissionRequest>,
        result: String,
        error: String,
        started_at: Time,
        updated_at: Time,
    }
    omit {
        project_id: String,
        reasoning: String,
        pinned: bool,
        command: String,
        chain: Vec<String>,
        /// `bot:<id>` for a task a bot started.
        owner: String,
        call_id: String,
        tool_calls: i64,
        failed_tools: i64,
        subagents: i64,
        tokens: i64,
        billed: Option<TokenTotals>,
        usage: Option<ContextUsage>,
        questions: Vec<QuestionRequest>,
        queue: Vec<QueuedPrompt>,
        exit_code: Option<i64>,
        ended_at: Option<Time>,
    }

    /// The fields of a running task that change often; only those that changed are set.
    struct SessionDelta { id: String, updated_at: Time, }
    omit {
        activity: Option<String>,
        tail: Option<String>,
        last_message: Option<String>,
        agent_session_id: Option<String>,
        model: Option<String>,
        transcript_ref: Option<String>,
        files: Option<i64>,
        additions: Option<i64>,
        deletions: Option<i64>,
        tool_calls: Option<i64>,
        failed_tools: Option<i64>,
        tokens: Option<i64>,
        billed: Option<TokenTotals>,
        usage: Option<ContextUsage>,
    }

    /// What the next message of a task may change, and why not.
    struct Followup {
        attachments: bool,
        model: bool,
        reasoning: bool,
        reason: String,
        permission_mode: bool,
        permission_mode_restarts: bool,
        permission_mode_reason: String,
    }

    struct TokenTotals {
        input: i64,
        output: i64,
        cache_read: i64,
        cache_write: i64,
        reasoning: i64,
        total: i64,
        /// Without what was read from the cache: the number to show.
        work: i64,
        cost_usd: f64,
        /// Models without a known price; `cost_usd` is then too low.
        unpriced: Vec<String>,
    }

    struct ContextUsage { source: String, at: Time, }
    omit {
        input_tokens: Option<i64>,
        output_tokens: Option<i64>,
        cached_tokens: Option<i64>,
        context_tokens: Option<i64>,
        context_window: Option<i64>,
        breakdown: Option<ContextBreakdown>,
    }

    struct ContextBreakdown {
        used_tokens: i64,
        window_tokens: i64,
        categories: Vec<ContextCategory>,
        at: Time,
    }
    omit { model: String, auto_compact_tokens: Option<i64>, }

    struct ContextCategory { name: String, tokens: i64, kind: ContextKind, }
    omit { items: Vec<ContextItem>, }

    struct ContextItem { name: String, tokens: i64, }
    omit { detail: String, }

    struct PermissionRequest {
        id: String,
        tool: String,
        summary: String,
        input: Value,
        /// `input` exactly as the agent wrote it: what the person approves.
        #[serde(rename = "inputJSON")]
        input_json: String,
        at: Time,
    }

    struct QuestionRequest { id: String, questions: Vec<Question>, at: Time, }
    omit { expires_at: Option<Time>, }

    struct Question {
        id: String,
        header: String,
        prompt: String,
        options: Vec<QuestionOption>,
        multiple: bool,
        allow_text: bool,
        secret: bool,
    }

    struct QuestionOption { id: String, label: String, description: String, }

    /// The values may answer a secret question.
    struct Answer { question_id: String, values: Vec<Secret>, }

    struct QueuedPrompt { id: String, text: String, state: QueueState, error: String, created_at: Time, }
    omit { model: String, reasoning: String, }

    struct Detection {
        kind: String,
        name: String,
        installed: bool,
        path: String,
        version: String,
        error: String,
        modes: Vec<Mode>,
        resume: bool,
        permissions: bool,
        status_feed: String,
        permission_modes: Vec<PermissionModeSupport>,
    }

    struct PermissionModeSupport {
        mode: PermissionMode,
        available: bool,
        /// The agent has no such mode; the daemon uses the closest one.
        approximated: bool,
        detail: String,
    }

    struct LaunchOptions {
        machine: String,
        harnesses: Vec<HarnessOption>,
        projects: Vec<ProjectOption>,
        directories: Vec<DirectoryOption>,
        worktree: bool,
        unavailable_reason: String,
    }

    struct HarnessOption {
        id: String,
        name: String,
        available: bool,
        executable: String,
        version: String,
        reasoning: Vec<String>,
        custom_model: bool,
        modes: Vec<Mode>,
        structured: bool,
        interactive: bool,
        unavailable_reason: String,
        models: Vec<ModelOption>,
        permission_modes: Vec<PermissionModeSupport>,
    }

    struct ModelOption { id: String, name: String, reasoning: Vec<String>, default: bool, }

    struct ProjectOption { id: String, name: String, path: String, machine: String, git: bool, }

    struct DirectoryOption { path: String, name: String, git: bool, }

    struct StartSpec {
        kind: String,
        dir: String,
        prompt: String,
        model: String,
        mode: Mode,
        command: String,
        title: String,
        permission_mode: PermissionMode,
        confirm_yolo: bool,
        new_worktree: bool,
        branch: String,
        base_ref: String,
        parent_id: String,
        group: String,
        /// Starting the same key twice gives one task.
        key: String,
    }
    omit { project_id: String, machine: String, reasoning: String, attachment_ids: Vec<String>, }

    struct DetectRequest { refresh: bool, }

    struct OptionsRequest { machine: String, }

    struct ListRequest { limit: i64, offset: i64, }

    struct RenameRequest { id: String, title: String, }

    struct PinRequest { id: String, pinned: bool, }

    struct RestartRequest { id: String, fresh: bool, prompt: String, }

    struct SendRequest {
        id: String,
        text: String,
        attachment_ids: Vec<String>,
        model: String,
        reasoning: String,
    }

    struct QueueRef { id: String, queue_id: String, }

    struct PermissionModeRequest { id: String, mode: PermissionMode, confirm_yolo: bool, }

    struct ApproveRequest { id: String, request_id: String, allow: bool, reason: String, }

    struct AnswerRequest { id: String, request_id: String, answers: Vec<Answer>, cancel: bool, }

    struct EventsRequest { id: String, after: i64, limit: i64, }

    struct TranscriptRequest { id: String, limit: i64, }

    struct ReviewRequest { id: String, decision: ReviewDecision, note: String, }

    struct CheckRequest { id: String, command: String, }

    struct PublishRequest { id: String, spec: PublishSpec, }

    struct PublishSpec {
        message: String,
        push: bool,
        pr: bool,
        title: String,
        body: String,
        base: String,
        draft: bool,
        /// The person agreed to the push.
        confirmed: bool,
    }

    struct AttachmentUpload { name: String, data_base64: String, }

    struct Attachment { id: String, name: String, size: i64, mime: String, }

    struct FileRequest { id: String, path: String, }

    /// A file a task shows; `data` is base64.
    struct TaskFile { name: String, path: String, mime: String, size: i64, truncated: bool, }
    omit { text: String, data: String, }

    /// An image a task made; `data` is base64.
    struct Artifact { mime: String, data: String, }

    struct ReviewDiff {
        session_id: String,
        base_ref: String,
        dir: String,
        files: i64,
        additions: i64,
        deletions: i64,
        truncated: bool,
        diff: DiffResult,
        error: String,
    }

    struct DiffResult { files: Vec<DiffFile>, additions: i64, deletions: i64, truncated: bool, }

    struct DiffFile {
        path: String,
        status: FileStatus,
        binary: bool,
        additions: i64,
        deletions: i64,
        hunks: Vec<DiffHunk>,
    }
    omit { old_path: String, }

    struct DiffHunk {
        header: String,
        old_start: i64,
        old_lines: i64,
        new_start: i64,
        new_lines: i64,
        lines: Vec<DiffLine>,
    }

    struct DiffLine { kind: LineKind, text: String, old: i64, new: i64, }
}

/// One entry of a task's history. `text` is at most 16 KiB.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "raw::RawEvent", into = "raw::RawEvent")]
pub struct Event {
    pub id: i64,
    pub session_id: String,
    pub at: Time,
    pub text: String,
    pub body: EventBody,
}

mod raw {
    use super::{Event, EventBody, Time, Value};

    wire! {
        struct RawEvent { id: i64, session_id: String, at: Time, kind: String, text: String, data: Value, }
    }

    impl From<RawEvent> for Event {
        fn from(raw: RawEvent) -> Self {
            let body = EventBody::new(raw.kind, raw.data);
            Self { id: raw.id, session_id: raw.session_id, at: raw.at, text: raw.text, body }
        }
    }

    impl From<Event> for RawEvent {
        fn from(event: Event) -> Self {
            Self {
                id: event.id,
                session_id: event.session_id,
                at: event.at,
                kind: event.body.kind().into(),
                text: event.text,
                data: event.body.into_data(),
            }
        }
    }
}

macro_rules! bodies {
    (
        text { $($(#[$pm:meta])* $plain:ident $plain_kind:literal,)* }
        data { $($(#[$m:meta])* $variant:ident $kind:literal $data:ty,)* }
    ) => {
        /// What happened, with the data of that kind of event.
        #[derive(Clone, Debug, PartialEq)]
        pub enum EventBody {
            $($(#[$pm])* $plain,)*
            $($(#[$m])* $variant($data),)*
            /// A kind this version does not know, or data in another form than expected.
            Other { kind: String, data: Value },
        }

        impl EventBody {
            pub fn kind(&self) -> &str {
                match self {
                    $(Self::$plain => $plain_kind,)*
                    $(Self::$variant(_) => $kind,)*
                    Self::Other { kind, .. } => kind,
                }
            }

            fn new(kind: String, data: Value) -> Self {
                let body = match kind.as_str() {
                    $($plain_kind => Some(Self::$plain),)*
                    $($kind => crate::wire::null_is_default(&data).map(Self::$variant).ok(),)*
                    _ => None,
                };
                body.unwrap_or(Self::Other { kind, data })
            }

            fn into_data(self) -> Value {
                match self {
                    $(Self::$plain => Value::Null,)*
                    $(Self::$variant(data) => serde_json::to_value(data).expect("event data is plain data"),)*
                    Self::Other { data, .. } => data,
                }
            }
        }
    };
}

bodies! {
    text {
        Prompt "prompt",
        Working "working",
        Activity "activity",
        NeedsInput "needs_input",
        System "system",
        Error "error",
        /// `text` is the path of the agent's own transcript.
        Transcript "transcript",
    }
    data {
        Init "init" Init,
        Message "message" MessageInfo,
        Reasoning "reasoning" Id,
        Tool "tool" ToolCall,
        ToolResult "tool_result" ToolCall,
        Permission "permission" PermissionRequest,
        Decision "decision" Decision,
        /// The agent no longer waits for this permission.
        PermissionCancel "perm_cancel" Id,
        Question "question" QuestionRequest,
        Answer "answer" Answered,
        /// The agent no longer waits for this answer.
        QuestionCancel "question_cancel" Id,
        Usage "usage" Box<ContextUsage>,
        Image "image" Image,
        ImageStatus "image_status" ImageStatus,
        File "file" FileChange,
        Sources "sources" Sources,
        Subagent "subagent" Subagent,
        Guardrail "guardrail" Guardrail,
        TurnDone "turn_done" TurnDone,
        Exit "exit" Exit,
    }
}

impl Default for EventBody {
    fn default() -> Self {
        Self::Other { kind: String::new(), data: Value::Null }
    }
}

wire! {
    struct Init { agent_session_id: String, model: String, }

    struct MessageInfo { id: String, phase: Phase, }

    struct ToolCall {
        /// Empty for an agent in a terminal, which reports no results either.
        id: String,
        #[serde(alias = "tool")]
        name: String,
        status: ToolStatus,
    }
    omit { server: String, input: Value, output: String, }

    struct Decision { id: String, allow: bool, reason: String, tool: String, }

    struct Answered { id: String, answers: Vec<Answer>, cancelled: bool, }

    struct Image { id: String, path: String, mime: String, prompt: String, }

    struct ImageStatus { id: String, status: String, prompt: String, error: String, }

    struct FileChange {
        id: String,
        path: String,
        name: String,
        mime: String,
        status: String,
        summary: String,
    }

    struct Sources { id: String, items: Vec<Source>, }

    struct Source { id: String, title: String, url: String, snippet: String, }

    struct Subagent {
        id: String,
        name: String,
        status: String,
        task: String,
        message: String,
        tool_call_id: String,
    }

    struct Guardrail { id: String, kind: String, message: String, source: String, }

    struct TurnDone { ok: bool, result: String, }
    omit { subtype: String, status: String, }

    struct Exit { code: i64, stopped: bool, stderr: String, }
    omit {
        /// The connection to the other computer broke; the agent may still run.
        uncertain: bool,
    }
}

methods! {
    Detect "agents.detect" DetectRequest => [Detection];
    Options "agents.options" OptionsRequest => LaunchOptions;
    List "agents.list" ListRequest => [Session];
    Get "agents.get" Id => Session;
    Start "agents.start" StartSpec => Session slow;
    Restart "agents.restart" RestartRequest => Session slow;
    Stop "agents.stop" Id => Session;
    Remove "agents.remove" Id => Empty;
    Rename "agents.rename" RenameRequest => Session;
    SetPinned "agents.setPinned" PinRequest => Session;
    SetPermissionMode "agents.setPermissionMode" PermissionModeRequest => Session;
    SendMessage "agents.sendMessage" SendRequest => Session slow;
    QueueCancel "agents.cancelQueuedPrompt" QueueRef => Session;
    QueueResume "agents.resumeQueue" Id => Session;
    Approve "agents.approve" ApproveRequest => Empty;
    AnswerInput "agents.answerInput" AnswerRequest => Session;
    Events "agents.events" EventsRequest => [Event];
    Transcript "agents.transcript" TranscriptRequest => [Event];
    Diff "agents.diff" Id => ReviewDiff;
    Review "agents.review" ReviewRequest => Session slow;
    Check "agents.check" CheckRequest => Session slow;
    Publish "agents.publish" PublishRequest => Session slow;
    AttachmentsUpload "agents.uploadAttachment" AttachmentUpload => Attachment;
    AttachmentsDiscard "agents.discardAttachment" Id => Empty;
    TaskFileRead "agents.taskFile" FileRequest => TaskFile;
    ArtifactRead "agents.artifact" FileRequest => Artifact;
}
