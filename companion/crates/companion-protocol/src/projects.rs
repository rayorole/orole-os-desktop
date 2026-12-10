//! Folders with code, and their git worktrees (`projects.*`, `worktrees.*`). Times are Unix seconds.

use crate::{Empty, Id};

wire! {
    struct Project {
        id: String,
        name: String,
        machine_id: String,
        path: String,
        remote_url: String,
        last_opened: i64,
        created_at: i64,
        worktree_root: String,
        worktree_root_custom: bool,
        /// The folder is gone.
        missing: bool,
        is_git: bool,
    }

    struct ProjectRef { project_id: String, }

    struct AddRequest { path: String, }

    struct CreateRequest { name: String, path: String, }

    struct WorktreeRootRequest { id: String, root: String, }

    struct Worktree {
        id: String,
        project_id: String,
        name: String,
        path: String,
        branch: String,
        head: String,
        base_ref: String,
        is_main: bool,
        detached: bool,
        locked: bool,
        prunable: bool,
        created_at: i64,
        upstream: String,
        ahead: i64,
        behind: i64,
        staged: i64,
        unstaged: i64,
        untracked: i64,
        dirty: i64,
        /// The counts are real and not just 0.
        status_known: bool,
    }
    omit { error: String, }

    struct WorktreeCreateRequest { project_id: String, name: String, base_ref: String, }

    struct WorktreeRemoveRequest { id: String, force: bool, }
}

methods! {
    List "projects.list" Empty => [Project];
    Add "projects.add" AddRequest => Project;
    Create "projects.create" CreateRequest => Project;
    Open "projects.open" Id => Empty;
    Remove "projects.remove" Id => Empty;
    SetWorktreeRoot "projects.setWorktreeRoot" WorktreeRootRequest => Project;

    WorktreesList "worktrees.list" ProjectRef => [Worktree];
    WorktreesStatus "worktrees.status" ProjectRef => [Worktree];
    WorktreesCreate "worktrees.create" WorktreeCreateRequest => Worktree;
    WorktreesRemove "worktrees.remove" WorktreeRemoveRequest => Empty;
}
