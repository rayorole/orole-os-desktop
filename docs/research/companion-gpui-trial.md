# GPUI trial for Companion

Date: 2026-12-10. PC: Windows 11 build 22000, i7-9700K, RTX 2070 SUPER, main screen 1920 px wide at 164 Hz and 100%.
`gpui-kit =0.13.0`, Rust 1.100.1, release build. CPU is a percentage of **one** core. Throwaway code, not in the repository.
The owner was using the PC during the runs. Runs with bursts of mouse movement were repeated or are marked.

**Decision: use the `gpui-fast` variant, and a Home scene of 8 x 13 px cells with a 20 frames a second timer.**
Standard GPUI (`gpui-pre`) wakes at every screen refresh, also when idle or minimised. `gpui-fast` draws on demand.

## Results

| Question | Target | `gpui-pre` | `gpui-fast` | |
|---|---|---|---|---|
| Window opens on build 22000 | yes | yes | yes | pass |
| First frame after start | 1 s | 0.33 to 0.37 s | 0.31 to 0.34 s | pass |
| Home moving, 7 x 11 cells, 24 fps, 1280x800 | 5% | 5.7 to 6.7% | 3.9 to 6.5% | fail |
| Home moving, 8 x 13 cells, 20 fps timer, 1280x800 | 5% | not measured | 3.2% | pass |
| Home moving, 8 x 13 cells, 18 fps timer, maximised | 5% | not measured | 4.5% | pass |
| Still scene | 1% | 1.9% | 0.15% | pass on fast |
| Minimised | 1% | 1.6 to 2.5% | 0 to 0.5% | pass on fast |
| Scene stopped, not in front | 1% | 2.2% | 0 to 0.5% | pass on fast |
| 2,000 messages, following a growing answer: work / interval, 95th percentile | 16.7 ms | 2.3 / 6.6 ms | 2.7 / 7.6 ms | pass |
| The same with a 2,000-line code block and a 10,000-character word | 16.7 ms | 4.9 / 7.7 ms | 4.5 / 7.7 ms | pass |
| Scrolling near the end of that answer | 16.7 ms | 4.1 / 6.9 ms | 4.5 / 7.7 ms | pass, see below |
| Memory, working set | 250 MB | 53 to 70 MB | 53 to 77 MB | pass |
| First clean release build / later builds | | 6 min 18 s / 70 s | about 5 min for the dependencies / 100 s | |
| Size of the program | | 25 MB | 28 MB | |

- One `gpui-fast` run of the last chat case fell to 30 frames a second halfway. Two repeats did not. The cause is not known.
- A 20 fps timer gives about 18 frames a second, because of the Windows timer's resolution.
- Minimise, maximise, restore and close work (tested with window messages). The top 8 px of those buttons resize the window
  instead, a known GPUI fault; Companion's own title bar must deal with it.
- Text with accents, an emoji and a Chinese character arrives once and in order (window messages, not a real keyboard).

## Not tested, still open
- A real input method: none is installed on this PC. Dead keys and the emoji panel by hand.
- Dragging, snap layouts and edge resizing by hand. Press spring and gliding selection were not judged by eye.
- 150% scaling. The second screen at 200% was only looked at with `gpui-pre`: sharp.
- A moving mark while its window is fully covered. Windows' "Animation effects" switched off.

## What the next phases must know
- `gpui-kit = { version = "=0.13.0", default-features = false, features = ["component", "assets", "gpui-fast"] }`.
- **The app must embed its own Windows manifest** (Common-Controls 6, PerMonitorV2). Without it `gpui-fast` programs stop with
  "entry point TaskDialogIndirect not found". In `build.rs`: `cargo:rustc-link-arg-bins=/MANIFEST:EMBED` and
  `cargo:rustc-link-arg-bins=/MANIFESTINPUT:<path>`. Test programs need it too (`rustc-link-arg-tests`).
- `gpui-fast` redraws only what was notified: call `cx.notify()` for state kept outside entities.
- `window.paint_layer(bounds, |window| ..)` takes bounds on `gpui-fast`.
- `Window::is_window_active()` is true for a window behind another program's. Compare with `GetForegroundWindow()`. GPUI does
  not notice a fully covered window either: sample points with `WindowFromPoint`.
- Drive repeated motion with one own timer that stops when the window is hidden, not with a repeating GPUI animation.
- Worked: `gpui_kit::application().with_assets(gpui_kit::assets::Assets).run`, `gpui_kit::init(cx)`,
  `gpui_kit::open_window(options, cx, ..).detach_and_log_err(cx)`, `component::{Theme, TitleBar}`,
  `component::input::{Textarea, TextareaState, InputEvent}` with `auto_grow(1, 8).submit_on_enter(true)`,
  `component::message_scroller::{MessageScroller, MessageScrollerState}` with `remeasure_items` and `scroll_to_offset`,
  `component::text::TextView`, `base::text::TextViewState` with `markdown` and `push_str`, `canvas`, `window.paint_glyph`,
  `with_spring(id, SpringAnimation::new(SpringConfig::new(k, c, m)).to(v), ..)`, `svg().with_transformation(..)`.

## Phase 2

The real Companion of phase 2 (commit `dbdffae`), measured on 2026-12-10 and 11 on the same PC. Release build
(`cargo build --release -p companion-app`: stripped, thin LTO, one codegen unit), 35 MB, with the daemon built from the
same checkout (`go build ./cmd/daemon`). The scripts are copies of the trial's, adapted to the real app; they are not
in the repository.

**How.** Every run is on a separate, invisible desktop (`CreateDesktopW`), so nothing showed on the owner's screen. Each
run gets a new temporary `OROLE_HOME` (empty: no bots, no code tasks) and a daemon the script started; both the app
and that daemon are stopped by process id afterwards. The window is 1280x800 unless a line says otherwise. CPU is the
process' processor time over 30 s, after 6 s to settle, as a percentage of **one** core; GPU is the sum of its 3D
engines. Clicks are window messages posted to the app's own window. Other programs on the PC were not stopped.

On the invisible desktop no window is in front, and Home only moves while its window is in front. So the runs marked
*in front* use a second release build with debug assertions switched on for `companion-app` only
(`--config 'profile.release.package.companion-app.debug-assertions=true'`) and `COMPANION_IN_FRONT=1`, which makes the
app treat its window as being in front. Debug assertions cost a little, so those numbers are rather high than low. In
those runs a click put the caret in the message box first.

| Question | Target | Runs | Result | |
|---|---|---|---|---|
| Usable window, daemon already running ("warm") | 1 s | 5 | 416 to 769 ms, median 432 ms | pass |
| Usable window, daemon not running: the app starts it ("cold") | 1 s | 5 | 489 to 885 ms, median 616 ms | pass |
| Back from the tray: window visible | 150 ms | 3 x 3 | 1.0 to 12 ms (12 ms once, the rest under 3 ms) | pass |
| Back from the tray: picture equal to the one before hiding | 150 ms | 3 x 3 | 21 to 36 ms, including taking the pictures | pass |
| Idle, Home Still | 1% | 3 | 0.26 to 0.57%; in front 0.15 to 0.31% | pass |
| Idle, Home Off | 1% | 3 | 0.10 to 0.31%; in front 0.20 to 0.26% | pass |
| Idle, sidebar page (Automations) | 1% | 3 | 0.00%; in front 0.00 to 0.05% | pass |
| Idle, Home Alive but not in front (the scene rests) | 1% | 3 | 0.35 to 0.51% | pass |
| Home moving, in front, 1280x800, 20 fps timer | 5% | 3 + 3 | 3.75 to 4.42%, GPU 0.2 to 0.3% | pass |
| Home moving, in front, 1920x1080, 16 fps timer (wider than 1300 px) | 5% | 3 | 3.50 to 3.69%, GPU 0.4 to 0.6% | pass |
| Memory after 2 minutes, Home moving in front all the time | 250 MB | 3 | 69 MB working set, 81 to 82 MB private | pass |
| Memory after 2 minutes, Home not in front | 250 MB | 3 | 68 to 69 MB working set, 80 MB private | pass |

- "Usable" is the time from starting the program until a picture of the window (`PrintWindow`) differs in fewer than
  0.2% of its pixels from the picture 5 s after the start. The window opens once the settings are there (or after
  600 ms); in every run it showed its data as at rest at most 30 ms after the window was first found.
- "Cold" means that no daemon was running for the data folder, which had been used once before. The program files
  were in Windows' cache in every run: a start right after Windows starts was not measured.
- "Back from the tray": the script hid the window as closing it does (`SW_HIDE`), then sent `show` on the one-copy pipe,
  which is what a second start sends; a click on the tray icon calls the same code (`shell::bring_back`). Times are
  from writing to the pipe. The answer on the pipe came after 0.1 to 10.6 ms.
- Home rests 60 s after the last input. So that it moved for the whole 2 minutes, the memory runs in front posted a
  pointer move to the window every 5 s after the CPU reading (17 moves); at 120 s, 2.46 to 2.66% of the pixels changed
  in 0.3 s. The first runs of that row had only the click at the start: the scene had rested since about 62 s, and
  gave the same memory (69 MB working set, 79 to 81 MB private). The second 3 runs of "Home moving" at 1280x800 are
  the CPU readings of these memory runs.
- Every run in this table stayed between 65 and 75 MB working set.
- In every idle run no pixel changed within the one 0.3 s check, also with the caret in the message box. That check
  was too short: the review saw the caret blink every 0.5 s in a window that was not in front, 40 s after the last key.
  Home Still and Off took 0.1 to 0.6% while the Automations page took nothing, most likely for that blink.
- After that review the caret stops blinking 5 s after the last key, as Windows does (`CaretTimeout`). Measured again
  on 2026-12-11 (release build of that change on top of `841edc5`, Home Still, not in front, 3 runs): after a click into the
  message box 8 of 19 pictures 100 ms apart differed in the caret only; 10 s later 0 of 19 differed, and the app took
  0.00% of one core over the next 15 s.

**Not measured.**
- Switching chats within 100 ms and a key press visible in the next frame or two: phase 2 has no chat view yet.
- That the app never waits on the service on its drawing thread: not measured; the connection is read on its own
  thread by design (`companion-client`).
- A click on the real tray icon, and anything on the owner's own desktop: the invisible desktop has no tray, and nothing
  may show on the owner's screen.
- Bringing the window to the front when it comes back from the tray, and the activation that follows (Home waking up
  and drawing its first moving frame): off the owner's desktop the app skips `SetForegroundWindow`, so the times above
  cover showing the window and drawing it only.
- Frames per second of the moving scene: not counted. A data folder with many bots and tasks, 150% scaling, the second
  screen, and memory over hours of use.
