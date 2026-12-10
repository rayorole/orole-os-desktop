//! Connection to the daemon: pipe, sign-on, reconnect, requests and events.

mod endpoint;
#[cfg(feature = "test-support")]
mod fake;
mod launch;
mod limits;
mod link;

use std::time::Duration;

use companion_protocol::{DaemonEvent, Method, RpcError};
use futures::future::BoxFuture;
use serde_json::Value;

pub use endpoint::{data_dir, endpoint};
#[cfg(feature = "test-support")]
pub use fake::Fake;
pub use limits::Limits;
pub use link::{Client, Config};

/// Code of a call whose link was lost after it was sent: it may have run, so never repeat it unasked.
pub const DISCONNECTED: &str = "disconnected";

/// Code of a call that never left because there was no link: it did not run.
pub const NOT_SENT: &str = "not_sent";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkState {
    /// Looking for the daemon, or starting it for the first time.
    Connecting,
    Ready {
        version: String,
        pid: u32,
    },
    /// The daemon is being started again; `attempt` counts the starts of the last minute, at most 3.
    Restarting {
        attempt: u8,
    },
    /// Nothing more happens until [`Daemon::restart`]. `reason` is written for people.
    Stopped {
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ClientEvent {
    /// After each `Ready`, fetch again what is on screen: events are not replayed.
    Link(LinkState),
    /// `Unknown` is an event whose data could not be read. Topics Companion does not use are left out.
    Daemon(DaemonEvent),
}

pub trait Daemon: Send + Sync + 'static {
    /// Runs on any executor. Dropping the future tells the daemon to stop the work.
    fn call_raw(
        &self,
        method: &'static str,
        params: Value,
        timeout: Duration,
    ) -> BoxFuture<'static, Result<Value, RpcError>>;

    /// Tries again when stopped. When connected, asks the daemon to stop, waits until its process has
    /// ended and starts this app's own; tasks, terminals and bot computers end with it.
    fn restart(&self);

    fn link(&self) -> LinkState;
}

pub async fn call<M: Method>(daemon: &dyn Daemon, params: M::Params) -> Result<M::Result, RpcError> {
    let params = serde_json::to_value(params).expect("parameters are plain data");
    let result = daemon.call_raw(M::NAME, params, M::TIMEOUT).await?;
    // The error of serde can quote the answer, which can hold private text.
    M::decode(result)
        .map_err(|_| RpcError::new("bad_reply", format!("The answer to {} could not be read.", M::NAME)))
}
