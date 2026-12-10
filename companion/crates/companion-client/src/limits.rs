use std::time::Duration;

/// How long the client waits for a daemon. The app uses the default; tests have no time for it.
#[derive(Clone, Debug)]
pub struct Limits {
    /// For one sign-on.
    pub sign_on: Duration,
    /// For a daemon to start, to answer, or to hang up after it was asked to stop.
    pub answer: Duration,
    /// For the process of a daemon that hung up because it was asked to stop.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopping_may_take_longer_than_the_daemon_gives_its_parts() {
        let [tasks, jarvis, computers, computer_setup, connectors] = [5, 3, 20, 5, 10];
        let parts = Duration::from_secs(tasks + jarvis + computers + computer_setup + connectors);
        assert!(Limits::default().stop > parts);
    }
}
