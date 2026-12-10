//! Runs of automations that wait for a person (`automations.*`).

use serde_json::Value;

use crate::Empty;

text_enum! {
    enum RunStatus {
        Queued "queued",
        Running "running",
        WaitingApproval "waiting-approval",
        Succeeded "succeeded",
        Failed "failed",
        Canceled "canceled",
        /// The service ended during a step that must not run twice.
        Uncertain "uncertain",
    }
}

wire! {
    struct Run {
        id: String,
        automation_id: String,
        name: String,
        status: RunStatus,
        trigger_type: String,
        trigger_data: Value,
        chain: Vec<String>,
        error: String,
        created_at: i64,
        started_at: i64,
        finished_at: i64,
        /// The steps; Companion does not show them.
        definition: Value,
    }

    struct Approval { run_id: String, step_id: String, name: String, message: String, expires_at: i64, }

    struct ApproveRequest { run_id: String, step_id: String, approved: bool, note: String, }
}

methods! {
    ApprovalsList "automations.approvals.list" Empty => [Approval];
    Approve "automations.approve" ApproveRequest => Empty;
}
