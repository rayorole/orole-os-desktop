# Companion Phase 1: GPUI Trial Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Find out, with numbers from this PC, whether GPUI can carry Companion's design before any real screen is written.

**Architecture:** One throwaway binary outside the repository with a page per question. A `--measure <scenario>` switch drives each page by itself and prints its own frame times; an outside script reads CPU, GPU and memory of the process. Only the results enter the repository.

**Tech Stack:** Rust 1.100.1, `gpui-kit =0.13.0`, PowerShell for process counters.

**Spec:** `docs/superpowers/specs/2026-12-10-companion-design.md`, sections 6.3, 6.4 and 11. Master plan: `2026-12-10-companion.md`.

## Global Constraints

- The master plan's constraints apply. This code is a spike: no tests, not kept, not committed. It never connects to a daemon.
- Measure release builds only, on this PC (Windows 11 build 22000), with nothing else of ours running.
- A number that was not measured is reported as not measured.
- CPU is the process' processor time divided by wall time, as a percentage of **one** core. GPU is the sum of the process' 3D engine counters.
- **Work time** is the time spent producing a frame. **Interval** is the time between two frames. Both are reported, with the display's refresh rate beside them.
- The app logs how many frames it drew. A "moving" number counts only if the window was in front and the scene kept its frame rate.

## Review Focus

- The window is covered, minimised or behind another app while something animates: CPU must fall to idle.
- Display scaling above 100%: the character grid must stay sharp and cost no more than the target.
- Text typed with dead keys and an input method: no lost or doubled characters.
- Very long unbroken text and a huge code block in a streaming answer: scrolling stays smooth.
- Reduced motion on in Windows: the scene is one still frame and uses no CPU.

---

### Task 1: The window

- [ ] **Step 1:** Build a minimal window with a custom title bar in release mode. Record clean build time, incremental build time, exe size and `target` size.
- [ ] **Step 2:** Run it. Pass: it opens on build 22000, and minimise, maximise, restore, close, drag and resize work. Record any flash at start.
- [ ] **Step 3:** Record the time from process start to first drawn frame, five runs. Target: under 1 s.

### Task 2: The Home scene

- [ ] **Step 1:** Port `makeScene` from `companion-mockup.html`: 7 x 11 px cells, the same field, eyes, ripples and glass, 24 frames a second, with a real text box on top. Drive it with a timer, not with every screen refresh. Add the stop rules of design 6.3 that the mockup lacks: it stops when the window is not in front and after 60 s without input, and starts again on activation or input.
- [ ] **Step 2:** Try two ways to paint the characters (shaped text runs per row and tone; single glyphs) and keep the cheaper one.
- [ ] **Step 3:** Record CPU, GPU, memory, scene frames a second, work time and characters drawn for: moving without input and with pointer movement, each at 1280x800 and maximised; moving at the pixel sizes of 150% scaling; not in front; minimised; after 60 s without input; Still; reduced motion. Target: 23 to 24 frames a second under 5% of one core while moving, no scene frames and under 1% otherwise. Over target: coarser grid, then fewer frames, before Still becomes the default.

### Task 3: Conversation and motion

- [ ] **Step 1:** A page with 2,000 messages of mixed markdown and one answer growing by 40 characters every 50 ms.
- [ ] **Step 2:** Three separate runs, drawing on every refresh: (a) following the end while the answer grows; (b) scrolling old messages while it grows out of sight; (c) scrolling near the end so it stays visible. Repeat (a) and (c) with an answer that already holds 50,000 characters, including a 2,000-line code block and a 10,000-character string without spaces. Record median, 95th percentile and worst of work time and interval. Pass: 95th percentile of both under 16.7 ms. Record memory with everything loaded. Target: under 250 MB.
- [ ] **Step 3:** A button that shifts 1 px with a tint and springs back, a gliding selection, the three state marks at 30 frames a second. Record CPU and frames a second with one mark running: in front, visible but not in front, fully covered, minimised. Pass: at most 30 in front, fewer when not in front, none when covered or minimised. GPUI's Windows code does not notice a covered window, so record what does.

### Task 4: Typing

- [ ] **Step 1:** A message box that grows with its text. Enter sends, Shift+Enter makes a line.
- [ ] **Step 2:** Check accents by dead key and emoji by Windows' panel. Pass: text appears exactly once and in place. An input method for another language must be shown too (text appears in place, Enter commits it without sending). None is installed on this PC, so until the owner agrees to add one the verdict lists it as an open requirement, not as a pass.

### Task 5: Verdict

- [ ] **Step 1:** If a target fails with the default backend, build with `default-features = false` and `gpui-fast`, and repeat that measurement. `gpui-fast` replaces the whole core and not only the drawing, so if it passes, repeat Tasks 1 to 4 on it before recommending it. If it fails too, stop and bring the numbers to the owner.
- [ ] **Step 2:** Write `docs/research/companion-gpui-trial.md`: each question, number, target, pass or fail, what was not tested, and the exact API names that worked, for the next plans.
- [ ] **Step 3:** Commit that document: `docs: record the gpui trial for companion`.
