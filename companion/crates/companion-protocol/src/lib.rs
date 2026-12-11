//! Messages between Companion and the daemon: one JSON value per line, as in `internal/ipc`.
//!
//! Every field of a received type has a default, and a Go nil list arrives as an empty one.
//! Times are [`Time`] where Go writes text, and otherwise an `i64` in Unix milliseconds; the fields
//! that count in seconds say so.

#[macro_use]
mod wire;

mod events;
mod frame;
mod time;

pub mod agents;
pub mod automations;
pub mod chat;
pub mod daemon;
pub mod llm;
pub mod notifications;
pub mod policy;
pub mod projects;
pub mod sandbox;
pub mod search;
pub mod settings;

pub use events::DaemonEvent;
pub use frame::{Incoming, MAX_FRAME, PROTOCOL_VERSION, RpcError, decode, encode};
pub use time::Time;
pub use wire::{Empty, Id, Method, Secret};
