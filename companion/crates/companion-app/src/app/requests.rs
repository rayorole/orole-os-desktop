//! Requests that belong to no bot or task: what exactly is asked, and the owner's answer.

use companion_client::call;
use companion_protocol::{DaemonEvent, Empty, Id, RpcError, automations, policy};
use companion_state::NeedKind;
use gpui_kit::{AppContext, Context, Task};

use super::{
    App,
    rows::{Done, say, why},
};

/// All that is asked. A line has room for a part of it only.
pub struct Request {
    pub title: String,
    /// Who asks for what. The text may come from a bot or an outside tool, so it cannot be trusted to say that.
    pub facts: Vec<(&'static str, String)>,
    pub text: String,
    /// The names of a yes and a no.
    pub answers: (&'static str, &'static str),
}

/// One that has a page of its own shows its requests there. These have none, or it is gone.
fn who(actor: &str) -> String {
    match actor.split_once(':').unwrap_or((actor, "")) {
        ("user", "") => "You".into(),
        ("cli", "") => "The command line".into(),
        ("system", "") => "Orole OS".into(),
        ("automation", _) => "An automation".into(),
        ("bot", _) => "A bot".into(),
        ("agent", "external") => "A program outside Orole OS".into(),
        ("agent", _) => "A code task".into(),
        ("plugin", name) => format!("The plugin {name}"),
        _ => actor.into(),
    }
}

/// `reason` is left out: it names the rule of the service that led to asking.
fn permission(asked: &policy::Pending) -> Request {
    let facts = [
        ("Asked by", who(&asked.actor)),
        ("Action", asked.action.clone()),
        ("Applies to", asked.resource.clone()),
    ];
    Request {
        title: "Allow this?".into(),
        facts: facts.into_iter().filter(|(_, fact)| !fact.trim().is_empty()).collect(),
        text: asked.detail.trim().into(),
        answers: ("Allow once", "Don’t allow"),
    }
}

fn approval(asked: &automations::Approval) -> Request {
    let name = asked.name.trim();
    Request {
        title: if name.is_empty() { "An automation waits for you".into() } else { name.into() },
        facts: vec![],
        text: asked.message.trim().into(),
        answers: ("Approve", "Don’t approve"),
    }
}

impl App {
    /// Reads it again from the service. `None` when it does not wait any more.
    pub fn request(&self, kind: &NeedKind, cx: &gpui_kit::App) -> Task<Result<Option<Request>, String>> {
        let (daemon, kind) = (self.daemon.clone(), kind.clone());
        cx.background_spawn(async move {
            let found = async {
                Ok(match &kind {
                    NeedKind::Permission { request } => {
                        let all = call::<policy::PendingList>(&*daemon, Empty {}).await?;
                        all.iter().find(|asked| asked.id == *request).map(permission)
                    }
                    NeedKind::Automation { run, step } => {
                        let all = call::<automations::ApprovalsList>(&*daemon, Empty {}).await?;
                        all.iter().find(|asked| asked.run_id == *run && asked.step_id == *step).map(approval)
                    }
                    _ => None,
                })
            };
            found.await.map_err(|error: RpcError| format!("The request could not be read. {}", why(&error)))
        })
    }

    /// Only for this one time.
    pub fn answer(&mut self, kind: &NeedKind, yes: bool, cx: &mut Context<Self>) -> Done {
        let (daemon, of) = (self.daemon.clone(), kind.clone());
        let asked = cx.background_spawn(async move {
            match of {
                NeedKind::Permission { request } => {
                    let answer = policy::ResolveRequest { id: request, allow: yes, remember: false };
                    call::<policy::Resolve>(&*daemon, answer).await.map(drop)
                }
                NeedKind::Automation { run, step } => {
                    let answer = automations::ApproveRequest {
                        run_id: run,
                        step_id: step,
                        approved: yes,
                        note: "".into(),
                    };
                    call::<automations::Approve>(&*daemon, answer).await.map(drop)
                }
                _ => Ok(()),
            }
        });
        let kind = kind.clone();
        cx.spawn(async move |this, cx| {
            asked.await.map_err(|error| say("Your answer was not taken.", &error))?;
            // After an automation goes on, the service tells everybody.
            if let NeedKind::Permission { request } = kind {
                let _ =
                    this.update(cx, |this, cx| this.tell(DaemonEvent::PolicyResolved(Id::new(request)), cx));
            }
            Ok(())
        })
    }
}
