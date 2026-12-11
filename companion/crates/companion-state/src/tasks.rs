//! Code tasks, and what each of them is doing right now.

use std::collections::HashMap;

use companion_protocol::{
    Time,
    agents::{
        Event, EventBody, PermissionRequest, QuestionRequest, Session, SessionDelta, Status, ToolCall,
        ToolStatus,
    },
};

use crate::{first_line, first_text};

/// What a task is doing. `Working` when its agent does not tell more.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase<'a> {
    Approval(&'a PermissionRequest),
    Question(&'a QuestionRequest),
    /// It waits for the owner without a request to answer.
    Waiting,
    Idle,
    Done,
    Failed,
    Stopped,
    Lost,
    /// The turn is over, but this many helpers still work.
    Background(i64),
    /// The newest running tool, and how many run.
    Tool {
        call: &'a ToolCall,
        open: usize,
    },
    /// With the end of the thought, if the agent shows it.
    Thinking(&'a str),
    /// With the end of the text, if the agent shows it.
    Writing(&'a str),
    Compacting,
    PreparingTool,
    Working,
}

pub(crate) struct Task {
    pub session: Session,
    /// The time of the newest whole update. Deltas do not move it.
    full_at: Time,
    /// The revision of the last event, and of the last whole one.
    touched: u64,
    full_touched: u64,
    /// The status is from this link, not from before it was lost.
    pub known: bool,
    /// When the task began to wait for the owner.
    pub waits_since: i64,
}

impl Task {
    fn new(session: Session) -> Self {
        let waits_since = session.updated_at.unix_ms();
        Self { full_at: session.updated_at, touched: 0, full_touched: 0, known: true, waits_since, session }
    }

    fn replace(&mut self, session: Session) {
        if self.session.status != Status::NeedsYou || session.status != Status::NeedsYou {
            self.waits_since = session.updated_at.unix_ms();
        }
        (self.full_at, self.known) = (session.updated_at, true);
        self.session = session;
    }

    /// Takes a whole task that may be older than the deltas already applied.
    fn fold(&mut self, mut session: Session) {
        let full_at = session.updated_at;
        if self.session.updated_at > full_at {
            let held = &mut self.session;
            session.updated_at = held.updated_at;
            session.activity = std::mem::take(&mut held.activity);
            session.tail = std::mem::take(&mut held.tail);
            session.last_message = std::mem::take(&mut held.last_message);
            session.agent_session_id = std::mem::take(&mut held.agent_session_id);
            session.model = std::mem::take(&mut held.model);
            session.transcript_ref = std::mem::take(&mut held.transcript_ref);
            (session.files, session.additions, session.deletions) =
                (held.files, held.additions, held.deletions);
            (session.tool_calls, session.failed_tools) = (held.tool_calls, held.failed_tools);
            (session.tokens, session.billed) = (held.tokens, held.billed.take());
            session.usage = held.usage.take();
        }
        self.replace(session);
        self.full_at = full_at;
    }

    fn add(&mut self, delta: SessionDelta) {
        let held = &mut self.session;
        held.updated_at = delta.updated_at;
        set(&mut held.activity, delta.activity);
        set(&mut held.tail, delta.tail);
        set(&mut held.last_message, delta.last_message);
        set(&mut held.agent_session_id, delta.agent_session_id);
        set(&mut held.model, delta.model);
        set(&mut held.transcript_ref, delta.transcript_ref);
        set(&mut held.files, delta.files);
        set(&mut held.additions, delta.additions);
        set(&mut held.deletions, delta.deletions);
        set(&mut held.tool_calls, delta.tool_calls);
        set(&mut held.failed_tools, delta.failed_tools);
        set(&mut held.tokens, delta.tokens);
        held.billed = delta.billed.or(held.billed.take());
        held.usage = delta.usage.or(held.usage.take());
    }

    pub fn name(&self) -> String {
        first_text(&[&self.session.title, &first_line(&self.session.task)], "Code task")
    }

    /// Images are made by tasks of their own, which are not code tasks.
    pub fn shown(&self) -> bool {
        self.session.group != "images"
    }

    pub fn working(&self) -> bool {
        self.known && self.session.status == Status::Working
    }

    /// It can still do something by itself.
    pub fn active(&self) -> bool {
        matches!(self.session.status, Status::Working | Status::NeedsYou | Status::Idle)
    }

    /// Whether the last thing that happened is worth a look: not when the owner stopped it.
    pub fn ended(&self) -> bool {
        match self.session.status {
            Status::Done | Status::Failed | Status::Lost => true,
            Status::Stopped => !self.session.error.is_empty(),
            _ => false,
        }
    }

    /// Changes when a turn ends, and not with a rename, a pin or new counts.
    pub fn step(&self) -> String {
        let end = if self.ended() { self.session.status.as_str() } else { "" };
        format!("{}{end}", self.session.turns)
    }
}

fn set<T>(held: &mut T, new: Option<T>) {
    if let Some(new) = new {
        *held = new;
    }
}

/// What the history of a task says about now. Its entries may come in any order.
#[derive(Default)]
struct Turn {
    /// The entry that last ended or began a turn: tools from before it no longer run.
    cut: i64,
    /// The last entry that says whether the turn is over.
    over: (i64, bool),
    /// The last entry that says what the agent itself does.
    saying: (i64, Option<String>),
    tools: HashMap<String, Tool>,
}

#[derive(Default)]
struct Tool {
    started: i64,
    ended: i64,
    call: Option<ToolCall>,
}

impl Turn {
    /// Whether the entry can change the phase.
    fn add(&mut self, event: &Event) -> bool {
        let id = event.id;
        let mut saying = None;
        match &event.body {
            EventBody::Prompt | EventBody::TurnDone(_) | EventBody::Exit(..) => {
                self.cut = self.cut.max(id);
                self.over = later(self.over, (id, !matches!(event.body, EventBody::Prompt)));
                let cut = self.cut;
                self.tools.retain(|_, tool| tool.started.max(tool.ended) > cut);
            }
            EventBody::Working => self.over = later(self.over, (id, false)),
            EventBody::Tool(call) if call.status == ToolStatus::Running && !call.id.is_empty() => {
                let tool = self.tools.entry(call.id.clone()).or_default();
                if id > tool.started {
                    tool.started = id;
                    tool.call = (id > tool.ended).then(|| call.clone());
                }
            }
            EventBody::ToolResult(call) if !call.id.is_empty() => {
                let tool = self.tools.entry(call.id.clone()).or_default();
                tool.ended = tool.ended.max(id);
                if tool.ended > tool.started {
                    tool.call = None;
                }
            }
            EventBody::Activity => saying = Some(event.text.clone()),
            EventBody::Tool(_)
            | EventBody::ToolResult(_)
            | EventBody::Reasoning(_)
            | EventBody::Message(..) => {}
            _ => return false,
        }
        if id >= self.saying.0 {
            self.saying = (id, saying);
        }
        true
    }

    fn open(&self) -> (Option<&ToolCall>, usize) {
        let open = self.tools.values().filter(|tool| tool.started > self.cut && tool.call.is_some());
        let newest = open.clone().max_by_key(|tool| tool.started).and_then(|tool| tool.call.as_ref());
        (newest, open.count())
    }

    fn saying(&self, kind: &str) -> Phase<'_> {
        let text = self.saying.1.as_deref().unwrap_or_default();
        match kind {
            "codex" => match (text.strip_prefix("Thinking: "), text.strip_prefix("Writing: ")) {
                (Some(thought), _) => Phase::Thinking(thought),
                (_, Some(text)) => Phase::Writing(text),
                _ => Phase::Working,
            },
            "omp" => match text {
                "Thinking" => Phase::Thinking(""),
                "Writing a response" => Phase::Writing(""),
                "Preparing a tool call" => Phase::PreparingTool,
                "Compacting context" => Phase::Compacting,
                _ => Phase::Working,
            },
            _ => Phase::Working,
        }
    }
}

fn later(held: (i64, bool), new: (i64, bool)) -> (i64, bool) {
    if new.0 >= held.0 { new } else { held }
}

#[derive(Default)]
pub(crate) struct Tasks {
    held: HashMap<String, Task>,
    /// Kept apart: entries can come before the task they belong to.
    turns: HashMap<String, Turn>,
    /// The revision at which a task was removed.
    removed: HashMap<String, u64>,
}

impl Tasks {
    pub fn get(&self, id: &str) -> Option<&Task> {
        self.held.get(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Task> {
        self.held.values()
    }

    /// Whether the update is older than the last one, as far as the clock can tell.
    pub fn is_late(&self, session: &Session) -> bool {
        // After a lost link the first update counts, whatever the clock says.
        self.held.get(&session.id).is_some_and(|task| task.known && session.updated_at < task.full_at)
    }

    pub fn update(&mut self, session: Session, at: u64) -> bool {
        if self.removed.contains_key(&session.id) || self.is_late(&session) {
            return false;
        }
        let id = session.id.clone();
        let task = match self.held.remove(&id) {
            Some(mut task) => {
                task.fold(session);
                task
            }
            None => Task::new(session),
        };
        self.held.insert(id, Task { touched: at, full_touched: at, ..task });
        true
    }

    pub fn add(&mut self, delta: SessionDelta, at: u64) -> bool {
        let task = self.held.get_mut(&delta.id).filter(|task| task.session.updated_at <= delta.updated_at);
        task.map(|task| {
            task.add(delta);
            task.touched = at;
        })
        .is_some()
    }

    pub fn remove(&mut self, id: &str, at: u64) -> bool {
        self.removed.insert(id.into(), at);
        self.turns.remove(id);
        self.held.remove(id).is_some()
    }

    pub fn event(&mut self, event: &Event) -> bool {
        if self.removed.contains_key(&event.session_id) {
            return false;
        }
        let changed = self.turns.entry(event.session_id.clone()).or_default().add(event);
        changed && self.held.contains_key(&event.session_id)
    }

    pub fn load(&mut self, list: Vec<Session>, since: u64) {
        let mut before = std::mem::take(&mut self.held);
        self.removed.retain(|id, at| *at > since || !list.iter().any(|session| session.id == *id));
        for session in list {
            let id = session.id.clone();
            if self.removed.contains_key(&id) {
                continue;
            }
            let task = match before.remove(&id) {
                Some(task) if task.full_touched > since => task,
                Some(mut task) if task.touched > since => {
                    task.fold(session);
                    task
                }
                Some(mut task) => {
                    task.replace(session);
                    task
                }
                None => Task::new(session),
            };
            self.held.insert(id, task);
        }
        before.retain(|_, task| task.full_touched > since);
        self.held.extend(before);
        self.turns.retain(|id, _| self.held.contains_key(id));
    }

    pub fn phase(&self, id: &str) -> Option<Phase<'_>> {
        let session = &self.held.get(id).filter(|task| task.known)?.session;
        let turn = self.turns.get(id);
        if let Some(request) = session.pending.first() {
            return Some(Phase::Approval(request));
        }
        if let Some(request) = session.questions.first() {
            return Some(Phase::Question(request));
        }
        Some(match &session.status {
            Status::NeedsYou => Phase::Waiting,
            Status::Done => Phase::Done,
            Status::Failed => Phase::Failed,
            Status::Stopped => Phase::Stopped,
            Status::Lost => Phase::Lost,
            Status::Idle | Status::Other(_) => Phase::Idle,
            Status::Working => {
                let Some(turn) = turn else { return Some(Phase::Working) };
                if turn.over.1 && session.subagents > 0 {
                    return Some(Phase::Background(session.subagents));
                }
                match turn.open() {
                    (Some(call), open) => Phase::Tool { call, open },
                    _ => turn.saying(&session.kind),
                }
            }
        })
    }

    pub fn link_lost(&mut self) {
        self.turns.clear();
        for task in self.held.values_mut() {
            task.known = false;
        }
    }
}
