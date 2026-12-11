//! The one list of what waits for the owner.

use std::collections::{HashMap, HashSet};

use companion_protocol::{
    agents::{QuestionRequest, Status},
    automations::{Approval, Run, RunStatus},
    policy::Pending,
    sandbox::Handoff,
};

use crate::{
    Target,
    bots::Bots,
    first_line, first_text, one_line,
    tasks::{Task, Tasks},
};

/// One thing that waits for the owner.
#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    /// Stays the same as long as it is the same request.
    pub id: String,
    /// `None` when it belongs to no bot or task that is shown.
    pub target: Option<Target>,
    pub kind: NeedKind,
    /// One line.
    pub text: String,
    pub at_ms: i64,
    pub expires_ms: Option<i64>,
}

/// What is asked, with the ids to answer it.
#[derive(Clone, Debug, PartialEq)]
pub enum NeedKind {
    /// `policy.decide`.
    Permission {
        request: String,
    },
    /// A task wants to use a tool.
    Approval {
        request: String,
    },
    /// A task has a question.
    Question {
        request: String,
    },
    /// A task waits, but there is no request to answer.
    Attention,
    /// The last message of a bot is a question.
    BotQuestion,
    Automation {
        run: String,
        step: String,
    },
    /// A bot asks the owner to use its computer.
    Takeover,
}

/// The requests that are not part of a bot or a task.
#[derive(Default)]
pub(crate) struct Requests {
    pending: Vec<Pending>,
    /// The revision of the last event with the whole list.
    pending_at: u64,
    answered: HashSet<String>,
    /// With the time at which each was first seen.
    approvals: Vec<(Approval, i64)>,
    /// The revision at which a run went on.
    went_on: HashMap<String, u64>,
    handoffs: HashMap<String, (Handoff, u64)>,
}

impl Requests {
    pub fn pending(&mut self, items: Vec<Pending>, at: u64) {
        self.pending = items;
        self.pending_at = at;
        // The daemon makes its lists on several threads: one may still hold an answered request.
        self.pending.retain(|item| !self.answered.contains(&item.id));
    }

    pub fn load_pending(&mut self, items: Vec<Pending>, since: u64) {
        if self.pending_at <= since {
            self.pending(items, self.pending_at);
        }
    }

    pub fn answered(&mut self, id: String) {
        self.pending.retain(|item| item.id != id);
        self.answered.insert(id);
    }

    /// Whether the approvals have to be fetched: the event does not say what is asked.
    pub fn run(&mut self, run: &Run, at: u64) -> bool {
        if run.status == RunStatus::WaitingApproval {
            self.went_on.remove(&run.id);
            return !self.approvals.iter().any(|(held, _)| held.run_id == run.id);
        }
        self.approvals.retain(|(held, _)| held.run_id != run.id);
        self.went_on.insert(run.id.clone(), at);
        false
    }

    pub fn load_approvals(&mut self, list: Vec<Approval>, since: u64, now_ms: i64) {
        self.went_on.retain(|_, at| *at > since);
        let held = std::mem::take(&mut self.approvals);
        let same = |a: &Approval, b: &Approval| a.run_id == b.run_id && a.step_id == b.step_id;
        for approval in list.into_iter().filter(|approval| !self.went_on.contains_key(&approval.run_id)) {
            let at = held.iter().find(|(held, _)| same(held, &approval)).map_or(now_ms, |(_, at)| *at);
            self.approvals.push((approval, at));
        }
    }

    pub fn handoff(&mut self, handoff: Handoff, at: u64) {
        self.handoffs.insert(handoff.bot_id.clone(), (handoff, at));
    }

    pub fn load_handoffs(&mut self, list: Vec<Handoff>, since: u64) {
        self.handoffs.retain(|_, (_, at)| *at > since);
        for handoff in list {
            self.handoffs.entry(handoff.bot_id.clone()).or_insert((handoff, since));
        }
    }

    /// Everything that waits, oldest first.
    pub fn list(&self, bots: &Bots, tasks: &Tasks) -> Vec<Need> {
        let bot = |id: &str| bots.get(id).map(|_| Target::Bot(id.into()));
        let task = |id: &str| tasks.get(id).filter(|task| task.shown()).map(|_| Target::Task(id.into()));
        let mut needs = vec![];

        for item in &self.pending {
            let target = match item.actor.split_once(':') {
                Some(("bot", id)) => bot(id),
                Some(("agent", id)) => task(id),
                _ => None,
            };
            let detail = first_line(&item.detail);
            let asked = if detail.is_empty() {
                one_line(&format!("{} {}", item.action, item.resource))
            } else {
                detail
            };
            needs.push(Need {
                id: format!("permission:{}", item.id),
                target,
                kind: NeedKind::Permission { request: item.id.clone() },
                text: asked,
                at_ms: item.created_at,
                expires_ms: (item.expires_at > 0).then_some(item.expires_at),
            });
        }
        for (approval, at_ms) in &self.approvals {
            needs.push(Need {
                id: format!("automation:{}:{}", approval.run_id, approval.step_id),
                target: None,
                kind: NeedKind::Automation { run: approval.run_id.clone(), step: approval.step_id.clone() },
                text: first_text(&[&approval.message, &approval.name], "An automation waits for you"),
                at_ms: *at_ms,
                expires_ms: (approval.expires_at > 0).then_some(approval.expires_at),
            });
        }
        for (handoff, _) in self.handoffs.values().filter(|(handoff, _)| handoff.pending) {
            needs.push(Need {
                id: format!("takeover:{}:{}", handoff.bot_id, handoff.since),
                target: bot(&handoff.bot_id),
                kind: NeedKind::Takeover,
                text: first_text(&[&handoff.reason], "Needs your help on its computer"),
                at_ms: handoff.since,
                expires_ms: None,
            });
        }
        for held in bots.iter() {
            let Some((question, at_ms)) = held.asks() else { continue };
            needs.push(Need {
                id: format!("question:{}:{at_ms}", held.bot.id),
                target: Some(Target::Bot(held.bot.id.clone())),
                kind: NeedKind::BotQuestion,
                text: first_text(&[question], "A question"),
                at_ms,
                expires_ms: None,
            });
        }
        for task in tasks.iter().filter(|task| task.shown()) {
            of_task(task, &mut needs);
        }
        needs.sort_by(|a, b| (a.at_ms, &a.id).cmp(&(b.at_ms, &b.id)));
        needs
    }
}

fn of_task(task: &Task, needs: &mut Vec<Need>) {
    let session = &task.session;
    let need = |id: String, kind, text, at_ms| Need {
        id,
        target: Some(Target::Task(session.id.clone())),
        kind,
        text,
        at_ms,
        expires_ms: None,
    };
    let time = |at: companion_protocol::Time| if at.is_unset() { task.waits_since } else { at.unix_ms() };
    for request in &session.pending {
        let text = [one_line(&request.tool), one_line(&request.summary)];
        let text = text.into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(": ");
        let text = first_text(&[&text], "Waiting for your approval");
        let kind = NeedKind::Approval { request: request.id.clone() };
        needs.push(need(format!("task:{}:{}", session.id, request.id), kind, text, time(request.at)));
    }
    for request in &session.questions {
        let kind = NeedKind::Question { request: request.id.clone() };
        let id = format!("task:{}:{}", session.id, request.id);
        let expires_ms =
            request.expires_at.filter(|at| !at.is_unset()).map(companion_protocol::Time::unix_ms);
        needs.push(Need { expires_ms, ..need(id, kind, question(request), time(request.at)) });
    }
    if session.status == Status::NeedsYou && session.pending.is_empty() && session.questions.is_empty() {
        let text = first_text(&[&session.activity, &session.error], "Waiting for you");
        let id = format!("task:{}:{}", session.id, task.waits_since);
        needs.push(need(id, NeedKind::Attention, text, task.waits_since));
    }
}

fn question(request: &QuestionRequest) -> String {
    let texts = request.questions.iter().flat_map(|question| [&question.prompt, &question.header]);
    texts.map(|text| one_line(text)).find(|text| !text.is_empty()).unwrap_or_else(|| "A question".into())
}
