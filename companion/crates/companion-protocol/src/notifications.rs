//! Notices, and where they go (`notifications.*`).

use std::collections::BTreeMap;

use crate::{Empty, Secret};

text_enum! {
    enum Kind {
        Approval "approval",
        Failed "failed",
        Finished "finished",
        Reply "reply",
        Message "message",
    }

    enum Level { Info "info", Success "success", Warning "warning", Error "error", }

    enum ChangeKind { Created "created", Updated "updated", }
}

wire! {
    struct Notification {
        id: String,
        /// Unix seconds.
        at: i64,
        source: String,
        kind: Kind,
        title: String,
        body: String,
        level: Level,
        target: String,
        read: bool,
        needs_you: bool,
    }

    struct Change { kind: ChangeKind, unread: i64, needs_you: i64, sound: bool, }
    omit { notification: Option<Notification>, }

    struct ListRequest {}
    omit { needs_you: bool, limit: i64, }

    struct Page { items: Vec<Notification>, unread: i64, needs_you: i64, }

    struct MarkReadRequest { ids: Vec<String>, all: bool, }

    struct TestResult { notification: Notification, stored: bool, sound: bool, push: bool, }

    /// Per [`Kind`], as text.
    struct Prefs { kinds: BTreeMap<String, Channels>, }

    struct Channels { in_app: bool, sound: bool, push: bool, }

    /// Push notices through an ntfy server. Whoever knows the topic can read them.
    struct Ntfy { enabled: bool, server: String, topic: Secret, token_set: bool, }

    struct NtfyUpdate {
        enabled: bool,
        server: String,
        /// `None` keeps the stored token, an empty one removes it.
        token: Option<Secret>,
        regenerate_topic: bool,
    }

    struct NtfyTestResult { ok: bool, }
    omit { error: String, }
}

methods! {
    List "notifications.list" ListRequest => Page;
    MarkRead "notifications.markRead" MarkReadRequest => i64;
    Test "notifications.test" Empty => TestResult;
    PrefsGet "notifications.prefs.get" Empty => Prefs;
    PrefsSet "notifications.prefs.set" Prefs => Prefs;
    NtfyGet "notifications.ntfy.get" Empty => Ntfy;
    NtfySet "notifications.ntfy.set" NtfyUpdate => Ntfy;
    NtfyTest "notifications.ntfy.test" Empty => NtfyTestResult;
}
