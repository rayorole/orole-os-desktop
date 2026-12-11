//! The connection and the service itself.

use crate::{Empty, PROTOCOL_VERSION, Secret, Time};

wire! {
    /// The first message of a connection.
    struct HelloParams { min_version: u32, version: u32, token: Secret, client: String, }

    struct HelloResult { version: u32, daemon_version: String, pid: u32, }

    /// `*` is every topic, `chat.*` every topic that starts with `chat.`.
    struct SubscribeParams { topics: Vec<String>, }

    /// The id of the request to stop.
    struct CancelParams { id: u64, }

    struct Health {
        version: String,
        pid: u32,
        started_at: Time,
        uptime_sec: i64,
        db_version: i64,
        platform: String,
        go_version: String,
        goroutines: i64,
        #[serde(rename = "memAllocMB")]
        mem_alloc_mb: f64,
        terminals: i64,
        protocol_version: u32,
    }
}

impl HelloParams {
    pub fn new(token: impl Into<Secret>, client: impl Into<String>) -> Self {
        Self {
            min_version: PROTOCOL_VERSION,
            version: PROTOCOL_VERSION,
            token: token.into(),
            client: client.into(),
        }
    }
}

methods! {
    Hello "hello" HelloParams => HelloResult;
    Subscribe "subscribe" SubscribeParams => Empty;
    CancelRequest "cancel" CancelParams => Empty;
    HealthGet "daemon.health" Empty => Health;
    Shutdown "daemon.shutdown" Empty => Empty;
}
