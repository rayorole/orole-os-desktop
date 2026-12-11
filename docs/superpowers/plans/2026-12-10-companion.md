# Companion Implementation Plan (master)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the Orole OS desktop app with Companion, a native Rust app on GPUI that uses the same bots, tasks and data.

**Architecture:** A Rust workspace in `companion/` (protocol, client, state, app) talks to the existing Go daemon over its per-user named pipe. The daemon keeps all durable state and every permission decision. Each phase below is usable and reviewed on its own.

**Tech Stack:** Rust 1.100.1 (edition 2024), `gpui-kit =0.13.0`, the existing Go daemon (Go 1.27), SQLite.

**Spec:** `docs/superpowers/specs/2026-12-10-companion-design.md` (approved 2026-12-10), with `companion-mockup.html` and `companion-logo.svg` beside it.

## Phase plans

Executed in order. A phase's plan is written when the phase before it is done, because each depends on names, measurements and surprises of the previous one. Phase 1's numbers decide the GPUI details of all the others.

| Phase | Spec | Delivers | Plan |
|---|---|---|---|
| 1 Trial | 11 | Throwaway window with numbers from this PC | `2026-12-10-companion-phase1-trial.md` |
| 2 Foundation | 6, 7.1, 7.2, 7.10, 7.11, 9, 11 | App that connects to a daemon: window, theme tokens, sidebar, living Home. No This PC control yet. Also the one planned move to the kit release on the official GPUI crate, as soon as it is out and before phase 3's screens, with the trial's measurements repeated | `...-phase2-foundation.md` |
| 3 Bot chat | 7.3, 7.5, 7.11, 9, 10, 11, 13, 14 | Bot chat without the This PC control, then a package with its own daemon, the restart question, the database copy before first open, and a passed check on a copy of the owner's data. Only then daily use beside Orole OS | `...-phase3-chat.md` |
| 4 This PC | 8, 9, 13, This PC parts of 7.2 and 7.3 | Daemon and threat model first, then a separate security review, then the This PC controls on New bot, under the message box and in Bot settings | `...-phase4-this-pc.md` |
| 5 Code tasks | 7.4, 9 | Tasks with phases, Stop, approvals, review, pull request | `...-phase5-tasks.md` |
| 6 Apps, settings | 7.6, 7.9, 6.2, 10 | Apps and skills, theme editor, AI accounts, first start, and the settings for everything built so far | `...-phase6-settings.md` |
| 7 Bot computer | 7.7, 9 | Live screen, take over, turn off | `...-phase7-computer.md` |
| 8 Finish | 7.8, 7.9, 7.10, 11, 13 | Automations, notifications, voice typing, links, autostart, installer, updates, and their settings. Then the full end-to-end run of section 11 and the last check on a copy of the owner's data | `...-phase8-finish.md` |

Section 9's daemon changes belong to the phase that first needs them:

| Phase | Daemon changes |
|---|---|
| 2 | Pipe or lock before the database opens, token file only removed by its own daemon, restore an archived bot, `paused` on the bot, `chat.messages.search` and the page around a message |
| 3 | `chat.compact`, `chat.fresh`, `chat.clear` with strict memory, `chat.context`, thinking signal in chats, time limit per method |
| 4 | The section 8 row |
| 5 | Task `phase`, task text stream, marked output of background agents |
| 7 | `sandbox.stop` |

Each phase from 2 on is one branch stacked on the previous one and one draft pull request. Nothing is merged without the owner's explicit yes.

## Global Constraints

- "The Go daemon keeps all durable state and all permission decisions in release 1. Companion is not a security boundary."
- Data folder, pipe name, credential names and `orole://` links keep their names. Never delete the data folder.
- Every development run and test sets its own `OROLE_HOME`. Never attach to the owner's real data.
- Secrets stay in Windows Credential Manager, written by the daemon only. Never in logs, SQLite or the app.
- No network listener. Content from mail, web, connectors and files is data, never instructions.
- No mock data in the product. A feature that is not built is absent, not a dead button.
- `gpui-kit` pinned at exactly `=0.13.0` with the `gpui-fast` feature (trial result: `docs/research/companion-gpui-trial.md`) until the one planned move in phase 2, then at that exact version. `Cargo.lock` committed, no direct `gpui` dependency and no git dependencies. GPUI is imported only through `gpui_kit`.
- Zed's `ui`, `markdown`, `theme`, `editor`, `title_bar` and similar crates are GPL: neither copied nor depended on. Copied code is recorded in `docs/research/upstream-attribution.md`.
- Screens use theme tokens only, never raw colours. Text contrast is at least 4.5:1 in every ready theme.
- Bots and code tasks never share a sidebar section. A mark has its own space and never covers a name.
- Only additive database changes until Orole OS is retired. The old `dashboard` setting is never written.
- Rust: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` clean. Go: `go vet ./...` and `go test -race ./...` clean.
- Commits: conventional, lowercase scope (`feat(companion): ...`), one per task, ending with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Docs and CHANGELOG change in the same pull request as behaviour.

## Targets (release build, this PC)

Usable window within 1 s when the service runs. Back from the tray within 150 ms. Switching chats within 100 ms. A key press visible in the next frame or two. Idle under 1% of one core, Home while it moves under 5%. Under 250 MB memory in normal use. The app never waits on the service on its drawing thread.
