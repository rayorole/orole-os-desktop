//! The virtual computer of a bot (`sandbox.*`).

text_enum! {
    enum State {
        Off "off",
        Starting "starting",
        Running "running",
        Stopping "stopping",
        Failed "failed",
    }
}

wire! {
    struct BotRef { bot_id: String, }

    struct Status {
        bot_id: String,
        state: State,
        /// The person controls the computer, not the bot.
        taken_over: bool,
    }
    omit { error: String, }

    /// Whether the bot asks the person to take over its computer.
    struct Handoff { bot_id: String, pending: bool, }
    omit { reason: String, since: i64, }
}

methods! {
    StatusGet "sandbox.status" BotRef => Status;
    HandoffGet "sandbox.handoff" BotRef => Handoff;
}
