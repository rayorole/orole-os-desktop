//! The AI accounts of the owner, and which agents and models code tasks can use.

use std::sync::Arc;

use companion_client::{DISCONNECTED, Daemon, call};
use companion_protocol::{
    Empty, Id, RpcError,
    agents::{self, HarnessOption, Mode},
    llm::{self, CliAuth, CliStatus},
};
use futures::{FutureExt, future::Shared};
use gpui_kit::{AppContext, Context, Task};

use super::{
    App, AppEvent, Done,
    rows::{say, why},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Accounts {
    /// The service did not say yet.
    #[default]
    Unknown,
    /// With the ids of those that are connected, such as `claude`.
    Ready(Vec<String>),
    /// Nothing can answer. These can be signed in to.
    Missing(Vec<CliStatus>),
}

/// Those that can show their work in the app, also when they are not installed.
pub type Agents = Result<Arc<[HarnessOption]>, String>;

#[derive(Default)]
pub(super) struct State {
    accounts: Accounts,
    checking: Option<Task<()>>,
    agents: Option<Agents>,
    /// Asking takes the service seconds, so everybody waits for the same answer.
    asking: Option<Shared<Task<Agents>>>,
}

async fn read(daemon: &dyn Daemon) -> Result<Accounts, RpcError> {
    let all = call::<llm::ProvidersList>(daemon, Empty {}).await?;
    let connected: Vec<_> = all.into_iter().filter(|one| one.connected).map(|one| one.id).collect();
    if !connected.is_empty() {
        return Ok(Accounts::Ready(connected));
    }
    // Just after it started, the service does not know yet who is signed in. This makes it look.
    let tools = call::<llm::CliList>(daemon, Empty {}).await?;
    let usable = tools.iter().filter(|tool| tool.installed && tool.auth != CliAuth::SignedOut);
    let usable: Vec<_> = usable.map(|tool| tool.id.clone()).collect();
    Ok(if usable.is_empty() { Accounts::Missing(tools) } else { Accounts::Ready(usable) })
}

impl App {
    pub fn accounts(&self) -> &Accounts {
        &self.accounts.accounts
    }

    /// Asks the service again. What is known stays until it answers, and when it cannot.
    pub fn check_accounts(&mut self, cx: &mut Context<Self>) {
        let daemon = self.daemon.clone();
        let asked = cx.background_spawn(async move { read(&*daemon).await });
        self.accounts.checking = Some(cx.spawn(async move |this, cx| {
            let Ok(accounts) = asked.await else { return };
            let _ = this.update(cx, |this, cx| {
                if this.accounts.accounts != accounts {
                    this.accounts.accounts = accounts;
                    cx.emit(AppEvent::Accounts);
                }
            });
        }));
    }

    /// Only what somebody asked for before is asked again.
    pub(super) fn accounts_changed(&mut self, cx: &mut Context<Self>) {
        if self.accounts.checking.is_some() {
            self.check_accounts(cx);
        }
        if self.accounts.asking.take().is_some() {
            self.accounts.agents = None;
            cx.emit(AppEvent::Accounts);
        }
    }

    /// `None` until [`App::ask_agents`] has an answer.
    pub fn agents(&self) -> Option<&Agents> {
        self.accounts.agents.as_ref()
    }

    /// Asks once, and again after a failure or when the accounts changed.
    pub fn ask_agents(&mut self, cx: &mut Context<Self>) -> Shared<Task<Agents>> {
        if let Some(asking) = &self.accounts.asking
            && !matches!(self.accounts.agents, Some(Err(_)))
        {
            return asking.clone();
        }
        self.accounts.agents = None;
        let asked = self.call::<agents::Options>(agents::OptionsRequest::default(), cx);
        let asking = cx.spawn(async move |this, cx| {
            let shows = |agent: &HarnessOption| agent.structured && agent.modes.contains(&Mode::Structured);
            let got = asked.await.map_err(|error| why(&error));
            let got: Agents = got.map(|got| got.harnesses.into_iter().filter(shows).collect());
            let _ = this.update(cx, |this, cx| {
                this.accounts.agents = Some(got.clone());
                cx.emit(AppEvent::Accounts);
            });
            got
        });
        self.accounts.asking.insert(asking.shared()).clone()
    }

    /// Opens the sign-in page of the account in the browser and waits for it. Downloads its program first if needed.
    pub fn sign_in(&mut self, account: &CliStatus, cx: &mut Context<Self>) -> Done {
        let (daemon, id, installed) = (self.daemon.clone(), Id::new(account.id.clone()), account.installed);
        let name = account.name.clone();
        let asked = cx.background_spawn(async move {
            if !installed {
                let failed = format!("{name} was not downloaded.");
                let got = call::<llm::CliInstall>(&*daemon, id.clone()).await;
                got.map_err(|error| unfinished(&failed, &error))?;
            }
            let got = call::<llm::CliLogin>(&*daemon, id).await;
            got.map_err(|error| unfinished("You are not signed in.", &error))
        });
        cx.spawn(async move |this, cx| {
            let done = asked.await;
            // It may have worked without an answer.
            let _ = this.update(cx, Self::check_accounts);
            done.map(drop)
        })
    }
}

/// Trying this again does no harm.
fn unfinished(what: &str, error: &RpcError) -> String {
    if error.is(DISCONNECTED) || error.is("timeout") {
        return format!("{what} It took too long. Try again.");
    }
    say(what, error)
}
