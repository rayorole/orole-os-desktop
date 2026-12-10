# 0008: Companion is a native Rust app on GPUI

Status: accepted. Replaces [0001](0001-mygo-over-tauri-electron.md) for Companion; Orole OS keeps MyGo until Companion
has replaced it.

## Context
Orole OS works, but its owner does not enjoy using it: the look is inconsistent, the sidebar and settings are crowded,
and the window is a WebView2 page over a MyGo shell. The owner asked for a new, quiet app that is fast and alive (a Home
scene drawn in moving text characters, press and spring motion), and for the service to move to Rust after it
(`docs/superpowers/specs/2026-12-10-companion-design.md`, sections 1, 4 and 11). Options: keep MyGo and redo the React
app, a webview shell in Rust (Tauri), or a native Rust UI. A webview keeps the cost of a browser for every window and
draws the Home scene through the DOM or a canvas; a native UI draws it on the GPU in the app's own process.

## Decision
- **Rust on GPUI.** Companion is a Rust workspace in `companion/`: `companion-protocol`, `companion-client`,
  `companion-state` and `companion-theme` know nothing of GPUI, `companion-app` holds views, motion and Windows
  integration. GPUI comes through `gpui-kit = "=0.13.0"` (Apache-2.0) with the `gpui-fast` variant, pinned with a
  committed lock file and used through thin wrappers. Zed's own UI crates are GPL and are not copied.
- **Chosen by a trial on the owner's PC** (`docs/research/companion-gpui-trial.md`): the window opens on Windows 11
  build 22000; first frame 0.31 to 0.34 s; Home moving with 8 x 13 px cells 3.2% of one core with a 20 fps timer at
  1280x800 and 4.5% with an 18 fps timer maximised; a still scene 0.15%; minimised or behind other windows 0 to
  0.5%; a 2,000-message chat following a growing answer 2.7 ms of work per frame (95th percentile); 53 to 77 MB
  working set. Standard GPUI (`gpui-pre`) wakes at every screen refresh, also when idle or minimised (1.6 to 2.5%),
  so it was not chosen.
- **The real app of phase 2 meets the targets it could be measured against** (same document, "Phase 2"): a usable
  window 0.42 to 0.77 s after the start with the daemon running and 0.49 to 0.89 s when the app starts it, visible
  again from the tray within 12 ms, idle 0 to 0.6% of one core, Home moving 3.5 to 4.4%, 65 to 75 MB working set.
  Switching chats and key presses wait for the chat view of phase 3.
- **Not chosen:** keeping MyGo with a redone React app, or Tauri. Both keep a browser engine per window and would draw
  the Home scene in a page; neither was measured on this PC, so this is a judgement, not a number.
- **Go stays for now.** The Go daemon (`cmd/daemon`) keeps all durable state, every permission decision, agents,
  terminals, automations, connectors and the credential store. Companion talks to it over the existing per-user named
  pipe with its token (0002, 0003), and is not a security boundary. Phone setup, remote machines, plugins, terminals,
  the file browser and the mail and Drive pages stay in Orole OS until they come over. The service moves to Rust
  later, one area at a time, each with its own design (design section 12).

## Consequences
- Two languages in the repository: Rust 1.100.1 (`companion/rust-toolchain.toml`) beside Go. CI has a Windows job
  `companion` for fmt, clippy and tests.
- The messages are defined twice, in Go and in Rust: Go writes JSON samples (`companion/fixtures`) that the Rust
  protocol tests decode, so the two sides cannot drift without a failing test.
- GPUI left Zed's repository recently and `gpui-kit` is 0.x: its next release moves to the official crate, and that move
  is ours to make. `gpui-fast` redraws only what was notified; repeated motion runs on one own timer that stops when the
  window is not seen.
- The app embeds its own Windows manifest (Common Controls 6, PerMonitorV2); without it `gpui-fast` programs do not
  start.
- A clean release build takes 5 to 8 minutes, mostly GPUI; the program is about 35 MB.
- Orole OS stays installable and keeps MyGo until the owner says Companion has replaced it; its React and MyGo code is
  removed then, in a separate change.
