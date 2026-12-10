//! Fetches the lists that the store asks for.

use companion_client::{Daemon, call};
use companion_protocol::{Empty, RpcError, agents, automations, chat, policy, projects, sandbox, settings};
use companion_state::{Changes, Snapshot};
use futures::future::{join_all, try_join};

/// The most the daemon gives at once.
const PAGE: usize = 500;

/// `list` is one flag. `computers` are the bots that have one.
pub async fn fetch(
    daemon: &dyn Daemon,
    list: Changes,
    computers: Vec<String>,
    since: u64,
) -> Result<Snapshot, RpcError> {
    let mut got = Snapshot { since, ..Snapshot::default() };
    match list {
        Changes::BOTS => got.bots = Some(call::<chat::BotsList>(daemon, Empty {}).await?),
        Changes::TASKS => got.tasks = Some(tasks(daemon).await?),
        Changes::PROJECTS => got.projects = Some(call::<projects::List>(daemon, Empty {}).await?),
        Changes::SETTINGS => got.settings = Some(call::<settings::List>(daemon, Empty {}).await?),
        Changes::NEEDS => {
            let lists = try_join(
                call::<policy::PendingList>(daemon, Empty {}),
                call::<automations::ApprovalsList>(daemon, Empty {}),
            );
            let (pending, approvals) = lists.await?;
            (got.pending, got.approvals) = (Some(pending), Some(approvals));
            let asked = computers
                .into_iter()
                .map(|bot_id| call::<sandbox::HandoffGet>(daemon, sandbox::BotRef { bot_id }));
            // A bot that cannot be asked, for example because it was just archived, waits for nobody.
            got.handoffs = Some(join_all(asked).await.into_iter().flatten().collect());
        }
        _ => {}
    }
    Ok(got)
}

async fn tasks(daemon: &dyn Daemon) -> Result<Vec<agents::Session>, RpcError> {
    let mut all = vec![];
    loop {
        let request = agents::ListRequest { limit: PAGE as i64, offset: all.len() as i64 };
        let page = call::<agents::List>(daemon, request).await?;
        let last = page.len() < PAGE;
        all.extend(page);
        if last {
            return Ok(all);
        }
    }
}
