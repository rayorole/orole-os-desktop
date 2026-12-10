# Companion Phase 2: Foundation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A real Companion window that connects to a daemon and shows the sidebar, the living Home, New bot and search on real data.

**Architecture:** Rust workspace in `companion/`. `companion-protocol` (messages), `companion-client` (pipe, reconnect, daemon start), `companion-state` (plain Rust state from snapshots and events) and `companion-theme` (CSS token reader) know nothing of GPUI. `companion-app` holds views, scene, motion and Windows integration. The daemon gets five small additions.

**Tech Stack:** Rust 1.100.1 (edition 2024), `gpui-kit =0.13.0` with the variant chosen in `docs/research/companion-gpui-trial.md`, serde, tokio (pipe only), Go 1.27.

**Spec:** `docs/superpowers/specs/2026-12-10-companion-design.md` sections 6, 7.1, 7.2, 7.10, 7.11, 9, 11, with `companion-mockup.html` as the reference for look, layout and motion. Master plan: `2026-12-10-companion.md`; its Global Constraints apply to every task here.

## Global Constraints

- Those of the master plan, verbatim.
- Tasks 1 and 2 touch only Go, `migrations/`, `testdata` and docs. Tasks 3 to 8 touch only `companion/` unless a step says otherwise.
- A commit names its files (`git commit -- <paths>`); never `git add -A`, because tasks run side by side in one checkout.
- A running daemon in a test or check always has `OROLE_HOME` set to a new temporary folder, and is stopped by the test.
- Daemon lists may arrive as `null`: every list field decodes `null` and missing as empty. Unknown fields never fail decoding. Bot saves send unknown fields back.
- The connection is read on its own thread and never waits for drawing: the daemon drops a client that is 256 messages behind.
- A request that was written to the pipe is never sent again by itself.

## Review Focus

- The daemon dies while the window is open: one line at the top, up to three restarts, typed text survives, the screen is refetched. (Tasks 4, 8)
- Two copies of the daemon started at the same moment: the second never opens the database and never removes the first one's token. (Task 1)
- A bot or task name of 200 characters, in emoji or right-to-left text: the row stays one line and its mark keeps its own space. (Tasks 5, 7)
- A data folder with a trailing slash, other letter case or non-ASCII characters: same pipe name as Go. (Task 4)
- A pasted theme that is broken, hostile or unreadable: nothing loads, the rest applies, Ctrl+Shift+0 restores. (Tasks 6, 8)

---

### Task 1: Daemon start order

**Files:** Modify `internal/daemon/daemon.go` (`New`, `Run`, `cleanup`), `cmd/daemon/main.go` and other callers of `New` only as needed. Test: `internal/daemon/start_order_test.go`.

**Interfaces:** Produces: `New` takes the endpoint before it opens `orole.db` and returns `ErrRunning` (wrapped, `errors.Is`) when another daemon holds it. A daemon that was refused leaves the database file, its rows and `ipc.token` as they were.

- [ ] **Step 1:** Failing tests: `TestSecondDaemonDoesNotTouchDatabase` (first daemon runs, insert a message with status `running`, second `New` fails with `ErrRunning`, the row still says `running` and the migration table is unchanged), `TestTokenFileOnlyRemovedByItsOwner` (replace the file's content while the daemon runs, stop it, the file is still there), `TestNoRequestServedBeforeServicesAreReady` (a client that connects during `New` gets its `hello` answer only after registration, not an error).
- [ ] **Step 2:** Run `go test ./internal/daemon -run 'SecondDaemon|TokenFile|NoRequest'`. Expected: FAIL.
- [ ] **Step 3:** Implement. Listen first, keep the listener on the `Daemon`, and release it on every error path of `New`. `cleanup` reads the token file and removes it only if it equals `d.Token`.
- [ ] **Step 4:** `go vet ./... && go test -race ./internal/daemon/... ./internal/ipc/... ./cmd/...`. Expected: PASS.
- [ ] **Step 5:** CHANGELOG line and commit `fix(daemon): take the endpoint before opening the database`.

### Task 2: Daemon additions for the sidebar and search

**Files:** Modify `internal/chat/{api,store,manager,queue}.go`, `internal/daemon/svc_chat.go`. Create `internal/daemon/protocol_fixtures_test.go`, `companion/fixtures/*.json`. Tests beside the changed files.

**Interfaces:** Produces:
- `Bot.paused bool` (omitempty), from the queue's real state, also right after a client connects.
- `chat.bots.archived {}` -> `[]Bot`, newest archived first. `chat.bots.restore {id}` -> `Bot`; `not_found` for an unknown or active bot, `bad_request` at the 100-bot limit; publishes `chat.bot {id, action:"restored"}`.
- `chat.messages.search {query, botId?, limit}` -> `[]{botId, messageId, seq, role, author, at, snippet}`; limit default 20, max 50; newest first among equal rank; archived bots, hidden parts and phone-call threads excluded; the query is data, never search syntax.
- `chat.messages.around {botId, messageId, limit}` -> `{messages, hasMore, hasNewer}`, ascending `seq`, the message in the middle; default 50, max 200.
- Fixtures: one JSON file per type the Rust side decodes, written by `go test ./internal/daemon -run TestProtocolFixtures -update` from fully filled Go values and from zero values, and compared without `-update`. Types: Bot, BotInput, Message with every part type, delta, run, agents Session, SessionDelta, Event of each kind, Project, Worktree, policy Pending, settings, llm ProviderStatus and Model, search result, health. Plus `endpoints.json`: ten data folder spellings with the pipe hash Go computes.

- [ ] **Step 1:** Failing tests named after each bullet's behaviour, including `TestSearchTreatsOperatorsAsText` with the queries `"`, `a OR b`, `foo*`, `NEAR(` and `-x`, and `TestRestoreKeepsConversationAndMemory`.
- [ ] **Step 2:** Run them. Expected: FAIL.
- [ ] **Step 3:** Implement with the existing full-text index. No migration unless the index lacks a needed column; then additive only.
- [ ] **Step 4:** `go vet ./... && go test -race ./internal/chat/... ./internal/daemon/...`. Expected: PASS. Then run the fixtures test once without `-update`.
- [ ] **Step 5:** CHANGELOG lines and commits `feat(chat): restore archived bots, search messages and report paused queues`, `test(daemon): write protocol fixtures for companion`.

### Task 3: Workspace and protocol crate

**Files:** Create `companion/{Cargo.toml,Cargo.lock,rust-toolchain.toml,rustfmt.toml}`, `companion/crates/{companion-protocol,companion-client,companion-state,companion-theme,companion-app}`. Modify `.gitignore` (`/companion/target/`), `.github/workflows/ci.yml` (Windows job `companion`: fmt, clippy, test, `--locked`).

**Interfaces:** Produces in `companion_protocol`:
- `PROTOCOL_VERSION: u32 = 1`, `MAX_FRAME: usize = 4 << 20`.
- `RpcError { code: String, message: String }` with `Display` = message and `is(&self, code: &str) -> bool`.
- `Incoming::{Reply { id: u64, result: Result<Value, RpcError> }, Event { topic: String, data: Value }}`, `decode(line: &[u8]) -> Result<Incoming, serde_json::Error>`, `encode(id: u64, method: &str, params: &impl Serialize) -> Vec<u8>` (ends with `\n`).
- `trait Method { const NAME: &'static str; const TIMEOUT: Duration = 30 s; type Params: Serialize; type Result: DeserializeOwned; }` with one unit type per daemon method used in phases 2 and 3 (`chat::BotsList`, `chat::Send`, `agents::List`, ...).
- `DaemonEvent`, a typed enum of every topic phases 2, 3 and 5 use, with `Unknown { topic }`; `DaemonEvent::parse(topic: &str, data: Value) -> Result<DaemonEvent, serde_json::Error>`.
- Types in modules `chat`, `agents`, `projects`, `policy`, `settings`, `llm`, `daemon`. String enums have an `Other(String)` arm that survives a round trip. `BotInput` and `BotConfig` keep unknown fields.

- [ ] **Step 1:** Failing tests: every file in `companion/fixtures` decodes into its type and back into equal JSON (apart from `null` lists becoming empty); `null_lists_are_empty`; `unknown_fields_survive_a_bot_save`; `unknown_enum_values_round_trip`; `too_large_line_is_refused`.
- [ ] **Step 2:** Run `cargo test -p companion-protocol`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. Expected: clean.
- [ ] **Step 5:** Commit `feat(companion): add the workspace and protocol types`.

### Task 4: Client crate

**Files:** `companion/crates/companion-client/src/{lib,endpoint,link,launch,fake}.rs`, tests in `tests/`.

**Interfaces:** Consumes Task 3. Produces in `companion_client`:
- `data_dir() -> io::Result<PathBuf>` and `endpoint(dir: &Path) -> io::Result<String>`, both as `internal/paths` and `internal/ipc/transport_windows.go` compute them.
- `trait Daemon: Send + Sync + 'static { fn call_raw(&self, method: &'static str, params: Value, timeout: Duration) -> BoxFuture<'static, Result<Value, RpcError>>; fn restart(&self); fn link(&self) -> LinkState; }` and `async fn call<M: Method>(d: &dyn Daemon, p: M::Params) -> Result<M::Result, RpcError>`. Futures run on any executor; dropping one sends `cancel`.
- `Client::start(Config { data_dir, daemon_exe: Option<PathBuf>, app_version }) -> (Arc<Client>, async_channel::Receiver<ClientEvent>)`.
- `ClientEvent::{Link(LinkState), Daemon(DaemonEvent)}`; `LinkState::{Connecting, Ready { version, pid }, Restarting { attempt: u8 }, Stopped { reason }}`.
- `Fake` (feature `test-support`): scripted answers, recorded calls, `push(ClientEvent)`.

Rules: one connection, one dial at a time, `ipc.token` read again for each dial and never logged, anonymous pipe impersonation level, tokio named pipe because a blocking handle cannot read and write at once. `unauthenticated` just after a start is retried for 5 s. After `hello`, `subscribe ["*"]` comes before `Ready`. A lost link answers open calls with code `disconnected`. The daemon is started detached, with no inherited handles, `OROLE_HOME` set and `CREATE_NO_WINDOW`; at most three starts within 60 s, then `Stopped`. Events wait in an unbounded queue on our side so that the pipe is always drained.

- [ ] **Step 1:** Failing tests against a pipe server written in the test: `sends_hello_then_subscribe_then_ready`, `replies_out_of_order_reach_their_callers`, `lost_link_fails_open_calls_and_never_resends`, `rereads_token_on_every_dial`, `three_failed_starts_then_stopped`, `slow_consumer_does_not_block_the_pipe` (10,000 events with nobody reading), `dropping_a_call_sends_cancel`, `endpoint_matches_go` (from `endpoints.json`).
- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** An ignored-by-default test `real_daemon` (env `COMPANION_TEST_DAEMON` = path of a built `orole-daemon.exe`) starts it in a temporary `OROLE_HOME`, saves and lists a bot, kills that process by its id, sees `Restarting` then `Ready`, and shuts it down. Run it once. Expected: PASS.
- [ ] **Step 5:** Commit `feat(companion): add the daemon client`.

### Task 5: State crate

**Files:** `companion/crates/companion-state/src/{lib,store,bots,tasks,needs,sidebar,search,seen}.rs`.

**Interfaces:** Consumes Task 3. No I/O and no clock of its own: the time is passed in. Produces:
- `Store::default()`, `Store::apply(&mut self, event: DaemonEvent, now_ms: i64) -> Changes` (bit set: `BOTS | TASKS | PROJECTS | NEEDS | SETTINGS | CHAT`), `Store::load(&mut self, snapshot: Snapshot, now_ms: i64) -> Changes`, `Store::link_lost(&mut self)`.
- `Store::sidebar(&self, now_ms: i64, show_older: bool) -> Sidebar { bots: Vec<Row>, projects: Vec<Group> }`; `Row { target: Target, name: String, mark: Mark, pinned: bool }`; `Target::{Bot(String), Task(String)}`; `Mark::{None, New, Working, Failed, NeedsYou}` (the highest wins).
- `Store::needs(&self) -> &[Need]`: the one list of design 7.1; `Need { id, target: Option<Target>, kind, text, at_ms, expires_ms }`.
- `HeldOrder`: keeps the shown order while the pointer is over the list and applies the new one after it leaves. New rows appear at the end of their section while held; removed rows go at once.
- `Seen`: last looked-at time per target, serialised for the setting key `companion.seen`, at most 500 entries.
- `search(&Store, query: &str) -> Vec<Hit>` for bots, tasks, projects, settings tabs and commands: prefix of a word beats middle of a word, case and accents ignored.

- [ ] **Step 1:** Failing tests for each rule of design 7.1 (order, 14 days, grouping, what rises, one mark, no bots among tasks), plus `full_update_older_than_delta_keeps_newer_fields` (rule in `internal` React store `frontend/src/stores/agents.ts:24-56`), `event_during_fetch_wins_over_fetched_page`, `link_lost_forgets_running`, `order_is_held_under_the_pointer`, `images_group_and_draft_bots_are_hidden`, `same_request_is_counted_once`.
- [ ] **Step 2 to 4:** Run, implement, run. `cargo test -p companion-state` clean.
- [ ] **Step 5:** Commit `feat(companion): add the app state`.

### Task 6: Theme crate

**Files:** `companion/crates/companion-theme/src/{lib,parse,color,ready,contrast}.rs`, `themes/{companion,cobalt,moss,plum}.css`.

**Interfaces:** No dependency on the other crates. Produces: `Rgba { r, g, b, a: f32 }`, `Tokens` (one field per row of the table in design 6.2), `Theme { light: Tokens, dark: Tokens, radius: f32, font_sans: String, font_mono: String }`, `parse(css: &str) -> Parsed { theme: Theme, problems: Vec<Problem { line: usize, text: String, kind: Error | Warning }> }`, `ready() -> [(&'static str, &'static str); 4]`, `contrast(a: Rgba, b: Rgba) -> f32`, `set_token(css: &str, dark: bool, name: &str, value: &str) -> String` (keeps comments and order), `mix(a, b, t) -> Rgba`.

- [ ] **Step 1:** Failing tests: the exact values of the table for the Companion theme; hex 3/4/6/8, `rgb()`, `hsl()`, `oklch()`, names and bare HSL triplets; a real shadcn/ui theme with `@layer`, `--chart-1` and `--sidebar-primary` gives no problem; missing `--brand` uses `--primary`; `url()`, `var()`, `@import` and other selectors change nothing; a wrong value names its line and the rest applies; corners clamp to 0 to 20; unclosed blocks, 1 MB of input, null bytes and nested comments end quickly without a panic; every ready theme has at least 4.5:1 for `foreground`, `muted-foreground`, `primary-foreground`, `success` and `destructive` on the surfaces they are used on, light and dark.
- [ ] **Step 2 to 4:** Run, implement, run.
- [ ] **Step 5:** Commit `feat(companion): read themes from css tokens`.

### Task 7: Window, look, sidebar and Home

**Files:** `companion/crates/companion-app/src/{main,app,shell,title_bar,assets}.rs`, `ui/` (tokens as a GPUI global, button, choice, row, menu, mark, message box, dialog, toast), `sidebar.rs`, `home/{mod,scene}.rs`, `new_bot.rs`, `platform/{mod,windows}.rs`, `assets/fonts` (Host Grotesk and IBM Plex Mono with their licences), `companion/dev.ps1`, `app.manifest`, `build.rs`.

**Interfaces:** Consumes Tasks 3 to 6 and the API notes in `docs/research/companion-gpui-trial.md`. Produces: `App` (global entity with `Arc<dyn Daemon>` and `Store`; the only place that calls the daemon), `Route::{Home, Bot(String), Task(String), NewBot, Page(Page)}`, `App::go(Route)`, `ui::theme(cx) -> &UiTheme`, `ui::motion` (press, glide, spring, reduced motion), `platform::seen(window) -> Seen::{Front, Visible, Hidden}`.

- [ ] **Step 1:** Failing behaviour tests with `Fake`: the sidebar shows bots and tasks in separate sections; a 200-character name keeps its mark visible; Home preselects the last bot and project; Send on Home with a bot calls `chat.send` once with a `clientNonce` and opens the bot; with a code task calls `agents.start` once with a `key`, `mode: "structured"`, and does not write settings; a failed send keeps the text; New bot saves name and instructions; no bots offers New bot; the scene makes no frames when hidden, after 60 s without input, or with reduced motion.
- [ ] **Step 2 to 3:** Run, implement. Follow the mockup for every size, space and colour.
- [ ] **Step 4:** `dev.ps1` builds the daemon into `companion/target/daemon`, uses `profiles\companion-dev` and starts the app. Screenshots of Home and the sidebar in light and dark at 960x600 and 1280x800 are compared with the mockup and the differences fixed.
- [ ] **Step 5:** Commits per part, `feat(companion): ...`.

### Task 8: Search, trouble line, tray and one running copy

**Files:** `companion/crates/companion-app/src/{search,trouble,keys,tray,instance,window_state}.rs`.

**Interfaces:** Consumes Task 7.

- [ ] **Step 1:** Failing tests: Ctrl+K finds bots, tasks, messages (`chat.messages.search`, 150 ms after the last key, stale answers dropped), settings and commands, and archived bots with Restore at the end; `Restarting` shows one line and `Stopped` shows Try again and Open logs while the text in the box stays; after `Ready` the visible data is fetched again; an older daemon version shows the question of design 7.11 and restarts only on a yes; a window position on a screen that is gone is not restored.
- [ ] **Step 2 to 3:** Run, implement. One copy per data folder through a named mutex and a per-user pipe with the data folder's hash. Close hides to the tray. Keys of design 7.10.
- [ ] **Step 4:** Measure the master plan's targets on the release build with the trial's script: start, back from the tray, idle, Home moving, memory. Add the numbers to `docs/research/companion-gpui-trial.md` under "Phase 2".
- [ ] **Step 5:** Commits, AGENTS.md section for `companion/`, decision record replacing 0001, CHANGELOG.
- Known gap, for the chat of phase 3: a message found by search opens its bot at its latest message. Open it at the found message with `chat.messages.around` once the chat view exists.
