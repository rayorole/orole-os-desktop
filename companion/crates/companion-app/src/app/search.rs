//! What search asks the service: messages, and the archived bots that can come back.

use companion_client::{DISCONNECTED, NOT_SENT};
use companion_protocol::{Empty, Id, chat};
use gpui_kit::{Context, Task};

use super::{
    App,
    rows::{Done, say, why},
    service::unknown_method,
};

/// The most messages one search shows.
const MESSAGES: i64 = 12;

impl App {
    /// Newest first among equally good ones. `Err` is the whole line for the owner.
    pub fn search_messages(
        &self,
        query: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<Vec<chat::MessageHit>, String>> {
        let request = chat::SearchRequest { query, limit: MESSAGES, ..Default::default() };
        let asked = self.call::<chat::MessagesSearch>(request, cx);
        cx.spawn(async move |this, cx| {
            asked.await.map_err(|error| {
                if error.is(NOT_SENT) || error.is(DISCONNECTED) {
                    "Messages can be searched again once the service is back.".into()
                } else if unknown_method(&error) {
                    let _ = this.update(cx, |this, cx| this.lacks_method(cx));
                    "Messages could not be searched. This needs a newer service.".into()
                } else {
                    format!("Messages could not be searched. {}", why(&error))
                }
            })
        })
    }

    pub fn archived_bots(&self, cx: &mut Context<Self>) -> Task<Result<Vec<chat::Bot>, String>> {
        let asked = self.call::<chat::BotsArchived>(Empty {}, cx);
        cx.spawn(async move |this, cx| {
            asked.await.map_err(|error| {
                if unknown_method(&error) {
                    let _ = this.update(cx, |this, cx| this.lacks_method(cx));
                }
                why(&error)
            })
        })
    }

    /// The bot comes back with its conversation, in its old place.
    pub fn restore_bot(&mut self, id: String, cx: &mut Context<Self>) -> Done {
        let (asked, since) = (self.call::<chat::BotsRestore>(Id::new(id), cx), self.store.revision());
        cx.spawn(async move |this, cx| {
            let bot = asked.await.map_err(|error| say("The bot was not restored.", &error))?;
            let _ = this.update(cx, |this, cx| {
                let changes = this.store.put_bot(bot, since);
                this.changed(changes, cx);
            });
            Ok(())
        })
    }
}
