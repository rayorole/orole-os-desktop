//! The messages of the chats that were opened.

use std::collections::{HashMap, HashSet};

use companion_protocol::chat::{Message, MessageDelta, MessagePage, MessageStatus, Role};

/// How many messages a chat keeps while nobody reads back.
pub const MAX_MESSAGES: usize = 300;

/// The conversation with one bot: a run of messages without gaps up to the newest one.
#[derive(Default)]
pub struct Chat {
    messages: Vec<Message>,
    loaded: bool,
    has_more: bool,
    /// The link was lost since the last page: messages may be missing.
    gap: bool,
    reading_back: bool,
    /// The revision of the last event about a message.
    touched: HashMap<String, u64>,
    /// The revision at which the last page was asked for.
    page_at: u64,
    /// Pages asked for before this revision are about messages that are gone.
    cleared_at: u64,
}

impl Chat {
    /// Oldest first.
    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    /// Whether the first page is there.
    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// Whether the daemon has earlier messages.
    pub fn has_more(&self) -> bool {
        self.has_more
    }

    /// Whether the newest page has to be fetched (again).
    pub fn stale(&self) -> bool {
        !self.loaded || self.gap
    }

    /// What the owner sent while the bot was working, in the order it will be read.
    pub fn queue(&self) -> impl Iterator<Item = &Message> {
        self.messages.iter().filter(|message| {
            let shown = message.parts.is_empty() || message.parts.iter().any(|part| !part.hidden);
            let waits = message.role == Role::User && message.status == MessageStatus::Pending;
            waits && shown && message.author == "user"
        })
    }

    fn put(&mut self, message: Message, at: u64) -> bool {
        let held = self.messages.iter().position(|held| held.id == message.id);
        // Before the first one there may be others that were not fetched.
        let before = self.messages.first().is_some_and(|first| message.seq < first.seq);
        if held.is_none() && self.has_more && before {
            return false;
        }
        self.touched.insert(message.id.clone(), at);
        if let Some(held) = held {
            self.messages.remove(held);
        }
        let order = |message: &Message| (message.seq, message.created_at);
        let place = self.messages.partition_point(|held| order(held) <= order(&message));
        self.messages.insert(place, message);
        self.trim();
        true
    }

    fn add(&mut self, delta: &MessageDelta, at: u64) -> bool {
        let message = self.messages.iter_mut().rfind(|message| message.id == delta.message_id);
        let part = message.and_then(|message| message.parts.get_mut(delta.part));
        // Text that does not line up waits for the next whole message.
        let Some(part) = part.filter(|part| part.kind == delta.kind) else { return false };
        if part.text.encode_utf16().count() != delta.from {
            return false;
        }
        part.text.push_str(&delta.text);
        self.touched.insert(delta.message_id.clone(), at);
        true
    }

    /// Takes the newest page. What events said since the fetch began is newer than the page.
    fn load(&mut self, page: MessagePage, since: u64) {
        let held = std::mem::take(&mut self.messages);
        let touched = |message: &Message| self.touched.get(&message.id).is_some_and(|at| *at > since);
        let in_page: HashSet<&str> = page.messages.iter().map(|message| message.id.as_str()).collect();
        let floor = page.messages.first().map(|message| message.seq);

        // `touched` starts empty after a lost link, so a live message does not hide the gap before it.
        let joins = !self.gap
            || held.iter().any(|m| in_page.contains(m.id.as_str()) && !self.touched.contains_key(&m.id));
        let keep_older = self.loaded && page.has_more && joins;
        let older = |message: &Message| floor.is_some_and(|floor| message.seq < floor);
        let (older, rest): (Vec<_>, Vec<_>) = held.into_iter().partition(older);
        let mut messages = if keep_older { older } else { vec![] };
        if messages.is_empty() {
            self.has_more = page.has_more;
        }
        let live: Vec<_> = rest.into_iter().filter(touched).collect();
        let live_ids: HashSet<String> = live.iter().map(|message| message.id.clone()).collect();
        messages.extend(page.messages.into_iter().filter(|message| !live_ids.contains(&message.id)));
        messages.extend(live);
        messages.sort_by_key(|message| (message.seq, message.created_at));

        self.messages = messages;
        self.touched.retain(|_, at| *at > since);
        (self.loaded, self.gap, self.page_at) = (true, false, since);
        self.trim();
    }

    /// Takes the page that ends before the message with number `before`.
    fn load_older(&mut self, page: MessagePage, before: i64) -> bool {
        if !self.loaded || self.messages.first().is_none_or(|first| first.seq != before) {
            return false;
        }
        let older = page.messages.into_iter().filter(|message| message.seq < before);
        self.messages.splice(0..0, older);
        (self.has_more, self.reading_back) = (page.has_more, true);
        true
    }

    fn trim(&mut self) {
        if !self.reading_back && self.messages.len() > MAX_MESSAGES {
            for gone in self.messages.drain(..self.messages.len() - MAX_MESSAGES) {
                self.touched.remove(&gone.id);
            }
            self.has_more = true;
        }
    }
}

#[derive(Default)]
pub(crate) struct Chats {
    open: HashMap<String, Chat>,
}

impl Chats {
    pub fn get(&self, bot: &str) -> Option<&Chat> {
        self.open.get(bot)
    }

    pub fn open(&mut self, bot: &str, at: u64) {
        self.open.entry(bot.into()).or_insert_with(|| Chat { cleared_at: at, ..Chat::default() });
    }

    pub fn close(&mut self, bot: &str) {
        if let Some(chat) = self.open.get_mut(bot) {
            chat.reading_back = false;
            chat.trim();
        }
    }

    pub fn put(&mut self, message: Message, at: u64) -> bool {
        let chat = self.open.get_mut(&message.bot_id).filter(|_| message.call_id.is_empty());
        chat.is_some_and(|chat| chat.put(message, at))
    }

    pub fn add(&mut self, delta: &MessageDelta, at: u64) -> bool {
        self.open.get_mut(&delta.bot_id).is_some_and(|chat| chat.add(delta, at))
    }

    pub fn load(&mut self, bot: &str, page: MessagePage, since: u64) -> bool {
        let chat = self.open.get_mut(bot).filter(|chat| since >= chat.page_at.max(chat.cleared_at));
        chat.map(|chat| chat.load(page, since)).is_some()
    }

    pub fn load_older(&mut self, bot: &str, page: MessagePage, before: i64, since: u64) -> bool {
        let chat = self.open.get_mut(bot).filter(|chat| since >= chat.cleared_at);
        chat.is_some_and(|chat| chat.load_older(page, before))
    }

    pub fn cleared(&mut self, bot: &str, at: u64) -> bool {
        let chat = self.open.get_mut(bot);
        chat.map(|chat| *chat = Chat { loaded: true, cleared_at: at, ..Chat::default() }).is_some()
    }

    pub fn remove(&mut self, bot: &str) -> bool {
        self.open.remove(bot).is_some()
    }

    pub fn link_lost(&mut self) {
        for chat in self.open.values_mut() {
            // Lost again before a page came: what arrived in between does not close the first gap.
            if !chat.gap {
                chat.touched.clear();
            }
            chat.gap = true;
        }
    }
}
