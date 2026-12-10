use std::time::Duration;

/// How long the client waits for a daemon. The app uses the default; tests have no time for it.
#[derive(Clone, Debug)]
pub struct Limits {
    /// For one sign-on.
    pub sign_on: Duration,
    /// For a daemon to start, to answer, or to hang up after it was asked to stop.
    pub answer: Duration,
    /// For the process of a daemon that hung up because it was asked to stop.
    /// Above what `Daemon.cleanup` in internal/daemon/daemon.go gives its parts one after another.
    pub stop: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            sign_on: Duration::from_secs(5),
            answer: Duration::from_secs(30),
            stop: Duration::from_secs(90),
        }
    }
}
