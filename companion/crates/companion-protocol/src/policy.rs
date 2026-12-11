//! Actions that wait for an approval, and the rules that decide without asking (`policy.*`).

use crate::Empty;

text_enum! {
    enum Effect { Unknown "", Read "read", Write "write", Destructive "destructive", }

    enum Decision { Allow "allow", Ask "ask", Deny "deny", }
}

wire! {
    struct Pending {
        id: String,
        /// Who asks, such as `bot:<id>`.
        actor: String,
        action: String,
        resource: String,
        detail: String,
        effect: Effect,
        /// `effect` is only what the tool says about itself.
        from_hint: bool,
        reason: String,
        created_at: i64,
        expires_at: i64,
        can_remember: bool,
    }

    struct PendingItems { items: Vec<Pending>, }

    struct ResolveRequest { id: String, allow: bool, remember: bool, }

    struct Rule {
        id: i64,
        actor: String,
        action: String,
        resource: String,
        max_effect: Effect,
        decision: Decision,
        note: String,
        /// Unix seconds.
        created_at: i64,
    }

    struct RuleRef { id: i64, }
}

methods! {
    PendingList "policy.pending" Empty => [Pending];
    Resolve "policy.resolve" ResolveRequest => Empty;
    RulesList "policy.rules.list" Empty => [Rule];
    RulesAdd "policy.rules.add" Rule => Rule;
    RulesDelete "policy.rules.delete" RuleRef => Empty;
}
