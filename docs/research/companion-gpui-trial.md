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
