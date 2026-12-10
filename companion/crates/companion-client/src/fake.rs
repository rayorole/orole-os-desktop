//! A daemon without a pipe, for the tests of other crates.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_channel::{Receiver, Sender};
use companion_protocol::{Method, RpcError};
use futures::{FutureExt, channel::oneshot, future::BoxFuture};
use serde_json::Value;

use crate::{ClientEvent, Daemon, LinkState};

type Answer = Result<Value, RpcError>;
type Script = Arc<dyn Fn(Value) -> Answer + Send + Sync>;

/// Answers calls as scripted and remembers them. A call without a script fails with `not_found`, as
/// the real daemon does for a method it does not know.
pub struct Fake {
    state: Mutex<State>,
    events: Sender<ClientEvent>,
}

struct State {
    link: LinkState,
    scripts: HashMap<&'static str, Script>,
    held: HashMap<&'static str, Vec<(Value, oneshot::Sender<Answer>)>>,
    calls: Vec<(&'static str, Value)>,
    restarts: usize,
}

impl Fake {
    /// Connected from the start; only [`Fake::push`] sends events.
    pub fn start() -> (Arc<Self>, Receiver<ClientEvent>) {
        let (events, receiver) = async_channel::unbounded();
        let state = State {
            link: LinkState::Ready { version: "fake".into(), pid: 1 },
            scripts: HashMap::new(),
            held: HashMap::new(),
            calls: Vec::new(),
            restarts: 0,
        };
        (Arc::new(Self { state: Mutex::new(state), events }), receiver)
    }

    /// Answers every call of `M` from now on, and those that [`Fake::hold`] kept waiting.
    pub fn on<M: Method>(&self, script: impl Fn(Value) -> Answer + Send + Sync + 'static) {
        let script: Script = Arc::new(script);
        let mut state = self.state.lock().unwrap();
        state.scripts.insert(M::NAME, script.clone());
        let held = state.held.remove(M::NAME).unwrap_or_default();
        drop(state);
        for (params, reply) in held {
            let _ = reply.send(script(params));
        }
    }

    /// Keeps calls of `M` waiting until the next [`Fake::on`], as a slow daemon would.
    pub fn hold<M: Method>(&self) {
        self.state.lock().unwrap().held.entry(M::NAME).or_default();
    }

    /// Every call so far, oldest first, as method and parameters.
    pub fn calls(&self) -> Vec<(&'static str, Value)> {
        self.state.lock().unwrap().calls.clone()
    }

    /// How often [`Daemon::restart`] was asked for.
    pub fn restarts(&self) -> usize {
        self.state.lock().unwrap().restarts
    }

    /// Sends an event to the app; a link event also changes [`Daemon::link`].
    pub fn push(&self, event: ClientEvent) {
        if let ClientEvent::Link(link) = &event {
            self.state.lock().unwrap().link = link.clone();
        }
        let _ = self.events.try_send(event);
    }
}

impl Daemon for Fake {
    fn call_raw(&self, method: &'static str, params: Value, _: Duration) -> BoxFuture<'static, Answer> {
        let mut state = self.state.lock().unwrap();
        state.calls.push((method, params.clone()));
        if let Some(held) = state.held.get_mut(method) {
            let (reply, answer) = oneshot::channel();
            held.push((params, reply));
            return async { answer.await.expect("the fake daemon is gone") }.boxed();
        }
        let script = state.scripts.get(method).cloned();
        drop(state);
        let answer = match script {
            Some(script) => script(params),
            None => Err(RpcError::new("not_found", format!("unknown method {method}"))),
        };
        async { answer }.boxed()
    }

    fn restart(&self) {
        self.state.lock().unwrap().restarts += 1;
    }

    fn link(&self) -> LinkState {
        self.state.lock().unwrap().link.clone()
    }
}

#[cfg(test)]
mod tests {
    use companion_protocol::{DaemonEvent, Empty, Id, chat};
    use futures::executor::block_on;
    use serde_json::json;

    use super::*;
    use crate::call;

    #[test]
    fn answers_as_scripted_and_remembers_calls() {
        let (fake, _events) = Fake::start();
        fake.on::<chat::BotsGet>(|params| Ok(json!({ "id": params["id"], "name": "Mia" })));
        let bot = block_on(call::<chat::BotsGet>(&*fake, Id::new("b1"))).unwrap();
        assert_eq!((bot.id.as_str(), bot.name.as_str()), ("b1", "Mia"));
        let unknown = block_on(call::<chat::BotsList>(&*fake, Empty {}));
        assert!(unknown.unwrap_err().is("not_found"));
        assert_eq!(fake.calls(), [("chat.bots.get", json!({ "id": "b1" })), ("chat.bots.list", json!({}))]);
    }

    #[test]
    fn held_calls_wait_for_their_script() {
        let (fake, _events) = Fake::start();
        fake.hold::<chat::BotsList>();
        let mut waiting = Box::pin(call::<chat::BotsList>(&*fake, Empty {}));
        assert!(waiting.as_mut().now_or_never().is_none());
        fake.on::<chat::BotsList>(|_| Ok(Value::Null));
        assert_eq!(block_on(waiting), Ok(vec![]));
        assert_eq!(block_on(call::<chat::BotsList>(&*fake, Empty {})), Ok(vec![]));
    }

    #[test]
    fn pushed_events_arrive_and_change_the_link() {
        let (fake, events) = Fake::start();
        let pushed = [
            ClientEvent::Daemon(DaemonEvent::AgentRemoved(Id::new("a"))),
            ClientEvent::Link(LinkState::Restarting { attempt: 1 }),
        ];
        pushed.iter().for_each(|event| fake.push(event.clone()));
        assert_eq!([events.try_recv().unwrap(), events.try_recv().unwrap()], pushed);
        assert_eq!(fake.link(), LinkState::Restarting { attempt: 1 });
        fake.restart();
        assert_eq!(fake.restarts(), 1);
    }
}
