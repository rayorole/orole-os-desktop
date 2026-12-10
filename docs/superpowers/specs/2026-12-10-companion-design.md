# Companion: a new native app to replace Orole OS (design)

Date: 2026-12-10. Status: approved by the owner on 2026-12-10. Branch: `feat/companion-gpui`.
Mockup: [`companion-mockup.html`](companion-mockup.html) (open it in a browser; it is the reference for layout, look and
motion). Logo: [`companion-logo.svg`](companion-logo.svg).

Labels used below: **Owner** = decided by the owner. **Call** = my decision, open to correction.
Facts about today's code were read, not run, unless a line says otherwise. Four independent readers (builder, security,
facts, owner's view) checked the first draft; their findings are worked in.

## 1. Intent

Orole OS works, but its owner does not enjoy using it: the style is inconsistent, badges sit on top of content, the
sidebar and settings are crowded, the home page shows statistics nobody needs, and a code task looks the same whether
it is thinking, running something or answering. Bots also cannot do anything on the owner's PC without a code project.

Companion is a completely new Windows app, written in Rust on GPUI, with the same bots, tasks and data underneath. It is
the kind of app Grok and Grok Build are: quiet, neutral, centred on the conversation. It serves one person on their own
PC. It succeeds when the owner uses it all day, finds things without looking for them, and always sees what a bot is doing
and whether it needs them.

## 2. Goals, non-goals, anti-goals

**Goals for release 1**
1. A native GPUI app named Companion with none of the old look.
2. A short sidebar with bots and code tasks in separate sections. No Issues page.
3. Home is a place to type, with one living thing on it: the companion itself, drawn in moving text characters.
4. Bots can use this PC without a code project, asking first by default.
5. Compact and Clear are visible in every bot chat.
6. Thinking, running and answering look different in chats and in code tasks, and a running task can be stopped.
7. One simple model picker everywhere.
8. Settings in plain words on six short tabs.
9. Anyone can change the whole look with CSS tokens.
10. Connected apps, skills and the bot's own computer work.
11. Fast (targets in section 11).

**Goal after release 1:** replace the Go background service part by part in Rust until no Go is left (section 12).

**Non-goals for release 1**
- Moving the mouse, typing or taking screenshots on the owner's own desktop. "This PC" means files, commands and
  opening things: a bot can sort Downloads or open an app, but not click through a program. (Call)
- macOS and Linux.
- Sounds and real device vibration. The owner chose motion, and this Windows build has no haptics API.
- A drag-and-drop automation editor, an embedded terminal, a file browser, remote machines, plugin management, mail and
  Drive pages, and the phone-call setup wizard. Section 10 says what happens to each.

**Anti-goals (a failure even if it works)**
- Anything that looks like Orole OS, or like a generic card dashboard. A copy of xAI's logo, characters, fonts or icons.
- A badge, count, label or decoration that covers content.
- A statistic nobody asked for.
- The same thing shown or counted in two places with two answers.
- A bot's own file tools changing something the owner did not allow. (Commands are a different matter: section 8.)
- Losing existing bots, chats, memory, tasks or settings.

## 3. Constraints

- The Go daemon (`cmd/daemon`) keeps all durable state and all permission decisions in release 1. Companion talks to it
  over the existing per-user named pipe with its token. Companion is not a security boundary.
- The data folder (`%LOCALAPPDATA%\Orole`, or `OROLE_HOME`), pipe name, credential names and `orole://` links keep their
  names. Renaming them would cut the owner off from their data and saved sign-ins. Never delete the data folder.
- Development and tests always run with their own `OROLE_HOME`. Started from inside Orole they would otherwise attach to
  the owner's real data.
- Secrets stay in Windows Credential Manager, written by the daemon only. Never in logs, SQLite or the app.
- No network listener. Content from mail, web, connectors and files is data, never instructions.
- No mock data in the product. A feature that is not built is absent, not a dead button.
- Copied code is recorded in `docs/research/upstream-attribution.md`. Zed's own UI crates are GPL and must not be
  copied; `gpui` and `gpui-kit` are Apache-2.0.
- Merging a pull request needs the owner's explicit yes.

## 4. Approaches

| | What | Trade-off |
|---|---|---|
| **A. App first (chosen by the owner)** | New GPUI app on the existing Go daemon, then port the daemon part by part | Usable early, with all current data. Go remains for a while and needs some additions |
| B. Everything at once | New app and new Rust service before anything ships | Cleanest end state, but about 92,000 lines of working Go to redo before the owner sees a benefit |
| C. New app, keep Go for good | As A without the port | Least work, but the owner asked twice for the service in Rust too |

## 5. Owner's decisions

| Topic | Decision |
|---|---|
| Look | "A Grok AI type, Grok Build app". This replaces the earlier white-and-cobalt answer, which stays available as the Cobalt theme |
| Theme | Light and dark, following Windows. People can edit the theme with CSS tokens |
| Logo | Number 3, the little character with two eyes |
| Sidebar | Bots and code tasks in separate sections; mixing them is misleading. This replaces "one list" |
| Home | More alive but clean, with an animated ASCII and liquid-glass idea |
| Activity | Short step list: steps appear one by one and fold away when done |
| Feedback | Subtle press and spring motion, and playful motion. Not chosen: sounds, touchpad vibration |
| Built first | Bot chats, code tasks, connectors and skills, bot computer |
| Service | Rewritten in Rust as well, after the app |
| This PC, new bots | Ask first |

## 6. The look

### 6.1 Principles
- Nearly everything is ink at different strengths on a neutral surface. Colour is reserved: blue for live, new and the
  companion itself; amber for "needs you" and nothing else; green and red for added and removed or failed.
- One main button per view, black on light and white on dark. Buttons, choices and the message box are fully rounded;
  rows and cards use the theme's corner size.
- Surfaces are opaque. Shadows only on things that float. No Mica, blur or gradients: GPUI on this Windows build has none
  that are usable.
- Type: Host Grotesk (open licence), shipped as fixed weights 400, 500 and 600. Sizes 13, 14 (interface), 15 (answers),
  17 (Home) and 24 (page titles). IBM Plex Mono only for commands, code, the theme text and the Home scene.
- Each bot has a simple coloured shape made from its id, with the stored colour when there is one. The stored `avatar`
  is only a seed text, not an image; it is sent back unchanged on save. (Call)

### 6.2 Theme tokens, and how people edit them
A theme is a small CSS text with a `:root` block (light, plus corners and fonts) and a `.dark` block. Every colour in the
app comes from these tokens or is mixed from them; screens never use raw values.

| Token | Light | Dark | Used for |
|---|---|---|---|
| `--background` | `#ffffff` | `#131313` | conversation, pages |
| `--foreground` | `#171717` | `#ededeb` | text |
| `--sidebar` | `#f8f8f7` | `#181818` | sidebar, side panels |
| `--card` | `#ffffff` | `#1b1b1b` | message box, your messages, cards |
| `--popover` | `#ffffff` | `#202020` | menus, dialogs |
| `--accent` | `#f0f0ef` | `#262626` | hover, choices |
| `--muted-foreground` | `#62625f` | `#a0a09d` | quiet text |
| `--border` / `--input` | `#e7e7e5` / `#d2d2cf` | `#292929` / `#3a3a39` | lines / stronger lines |
| `--primary` / `--primary-foreground` | `#171717` / `#ffffff` | `#f1f1ef` / `#131313` | main button |
| `--brand` | `#1f3fe0` | `#5873ff` | companion, live and new marks |
| `--attention` | `#d98a0b` | `#eaa93a` | needs you |
| `--success` / `--destructive` | `#17774f` / `#b3261e` | `#5cc796` / `#ff8a80` | added, done / removed, failed |
| `--radius` | `10px` | same | corners (0 to 20 px) |
| `--font-sans` / `--font-mono` | Host Grotesk / IBM Plex Mono | same | any font installed in Windows |

- The names match shadcn/ui, so a theme made for it can be pasted in. Its tokens that Companion has no use for are
  accepted silently. Without `--brand`, `--primary` is used for it. (Call)
- **Settings, Look** has: light/dark/Windows, the Home scene, four ready themes (Companion, Cobalt, Moss, Plum), four
  colour pickers and a corner slider, and the CSS itself. All of them edit the same text. Changes show at once in the app.
- It is a token reader, not a browser: only custom properties in those two blocks. Colours as hex, `rgb()`, `hsl()`,
  `oklch()`, names and bare HSL triplets. `url()`, `var()`, other selectors and `@` rules do nothing, so a pasted theme
  can never load or run anything.
- A wrong value names its line in plain words and falls back to the default; everything else still applies. Text that
  becomes hard to read (under 4.5:1) gives a warning, not a refusal. Reset and Undo always bring back a readable app, and
  Ctrl+Shift+0 resets the theme from anywhere, in case somebody makes it unreadable. (Call)
- Each own theme is a `.css` file in `companion\themes` in the data folder, and also updates when edited in another
  editor. The chosen name is kept in the new setting key `companion.ui`.
- A unit test checks the contrast of every ready theme in light and dark.

### 6.3 Home's living scene
The logo's character sits in a pool, drawn entirely with text characters on a grid. The message box floats in front like
a piece of glass.
- The eyes follow the pointer, look at the text while the owner types, blink, and wander when nothing happens. The water
  ripples under the pointer and with each key. Clicking the character makes it hop. On the first open it rises once; on
  Send it dives.
- The glass is the same scene sampled at bent positions near the edge of the box and drawn fainter inside it. It clears
  further as soon as there is text, and nothing is drawn behind the box's buttons. So it needs no blur, only characters,
  which GPUI can paint.
- It uses `--brand` and `--foreground`, so it follows every theme.
- At most 24 frames a second. It stops when the window is hidden, minimised or not in front, and after a minute without
  input. Reduced motion shows one still frame. Settings offers Alive, Still and Off.

### 6.4 Motion
One family, 150 to 350 ms, interruptible, and only in answer to the person or to a real change of state. The Home scene is
the single exception. GPUI cannot scale ordinary elements, so a press is a tint and 1 px down.

| Moment | Motion |
|---|---|
| Press | Tint and 1 px down, spring back |
| Switch chats | The selection glides to the new row |
| Send | The message rises from the message box into place |
| Step done | Its mark slips away and the line settles to the left |
| Turn done | Steps fold into one line |
| Bot asks | The card springs in once. It does not keep pulsing |
| Compact done | The ring falls to its new level |
| Switches, choices | The thumb springs across |

Three state marks: **thinking** breathes, **running** is a turning ring, **writing** is three hopping dots, then a dot
follows the end of the text. Waiting is a still amber dot. Every state also differs in words, so colour and motion are
never the only signal. Only the current step moves. Reduced motion (Windows setting, or Companion's own) replaces all
movement with a short fade or nothing. These marks run at 30 fps at most, slower when the window is visible but not in
front, and stop when it cannot be seen.

## 7. Structure of the app

```
+----------------------+-----------------------------------------------+
| mark Companion     ? |  Title   project            actions   _ [] x  |
| New                  |                                               |
| Automations          |      conversation or page, one column         |
| Apps and skills      |                                               |
| Bots               + |                              optional side    |
|   Chief          (o) |                              panel: settings, |
|   Research           |                              computer or      |
| Code tasks         + |                              changed files    |
|   website            |                                               |
|     Faster uploads   |      ( + message box        model   send )    |
| Settings             |      This PC: Ask first     62% Compact Clear |
+----------------------+-----------------------------------------------+
```

### 7.1 Sidebar
- **Bots** and **Code tasks** are separate sections, each with its own `+`. Nothing from one ever appears in the other.
- Bots: all active ones. Pinned first, then by last activity. Tasks: grouped under their project folder, from the last 14
  days or not yet looked at; "Show older" for the rest, and always in search. (Call)
- What needs the owner goes to the top of its own section (for a task: its project goes up, and it is first in it).
- A row is one line: shape or task mark, name, and at most one mark, which has its own space so nothing can overlap the
  name. Amber dot: needs you, or failed. Turning ring: working. Blue dot and a bolder name: something new since you
  looked. No previews, counts or times.
- The order never changes under the pointer: changes wait until the pointer leaves the list. (Call)
- Right click and a hover "more" button open the same menu: pin, rename, and archive (bot) or delete (task).
  Delete removes the task, its conversation and attachments, and stops it first if it runs. Its worktree and branch stay
  unless the owner also ticks them. Archive says that the bot's own computer is deleted for good. **Archived bots** at the
  end of search brings a bot back; that needs a small daemon method.
- Search (Ctrl+K) finds bots, tasks, messages, settings and commands.
- **One source for "needs you".** A single store builds one list from pending permission requests, task approvals and
  questions, a bot's unanswered question, automation approvals and computer takeover requests. The sidebar, tray and
  notifications all read it. A request that belongs to no bot or task shows as one line at the top of the window.

### 7.2 Home and new things
- Home is the scene and one message box: "What do you need?", a choice between **Bot** and **Code task**, and below it
  which bot, or which project and Ask first / Full access. The last bot and project are preselected. A choice made here
  applies to this task only (today it silently changes the default). Choosing a project includes "Add a folder".
- The model choice shows only for a code task. A bot already has its own.
- **New bot** is one short page: name, what it does, This PC. Everything else comes later, in the bot's settings.
- No bots yet: Home offers New bot. No AI account yet: Home is the sign-in choice.

### 7.3 Bot chat
- Header: shape, name, then **Computer** (only when the bot has one) and **Bot settings**.
- Under the message box, always visible: **This PC** with its level, how full the chat is, **Compact** and **Clear**.
- One side panel at a time. If it would leave less than 480 px for the conversation, it covers the conversation instead.
- The owner's messages are a quiet outlined box over the full column; answers are plain text in full ink. Messages that
  came from a bot, task, automation or call say so: the daemon stores them all as `role: user`, so `author` decides.
- Must work as today: attachments (max 10), @mentions, skills, research mode, dictation, stop, queueing messages while
  the bot works, pausing and removing queued messages, copy, regenerate, retry, quote, search in the chat, loading
  earlier messages, question cards (single, several, free text), drafts per chat, task and computer cards. Files, skills
  and research share the one `+` menu. Structured cards without their own view use a readable general one.

**Step list (chats and tasks).** Each step is one line: a verb in ink and the thing in grey ("Read upload.ts", "Ran bun
test, 18 passed"). The current step has its moving mark and, for a command, its live output in a small box; for thinking,
up to two lines of the thought. Finished steps become past tense. Only when the whole turn is over do the steps fold into
"Worked 11s, 4 steps", which opens again on click; a step opens to its details. Text the bot wrote between steps is part
of the answer and never folds away. A failed step stays visible, in words.
Today's service drops the thinking signal in chats. Passing it on is in section 9; where an account really sends none,
the step says "Working", never "Thinking".

**Keeping a chat healthy**
- The ring and percentage show only when the model's limit is known. Otherwise "Long chat" from 60 messages, or nothing.
- **Compact** summarises all but the last exchange so the bot stays quick. It shows as a step while it runs, then leaves a
  line that opens the summary. Every message stays readable. Not available while the bot works; hovering says why. Only
  the latest such line is shown; automatic compacting moves it. (Call)
- **Clear** empties the chat at once and offers Undo for 6 seconds; only then are the messages and sent files deleted.
  The bot's memory of the owner stays, and is first brought up to date. If that fails, nothing is deleted and the app
  offers Clear anyway. Closing to the tray carries on; if the app really quits in those seconds, nothing is deleted and
  the next start says so.
- **Start fresh** (in the same place, from the ring's menu): the bot starts without the earlier messages, which stay
  readable. It can still look them up when asked. (Call: an addition)

**Bot settings** (side panel, saved as you go with a quiet "Saved"): name and shape, what it does, This PC, own computer,
code tasks, apps and skills, memory, model. Other per-bot options of today keep their stored value and get no control in
release 1, except pause and archive. `chat.bots.save` replaces the whole bot, so the app sends back every field it does
not show.

### 7.4 Code task
- Header: title, project, and **Changes** once something changed. Same step list, answers and message box as a chat.
  Under the box: project, permission level, how full the chat is.
- Stop replaces Send while it runs and the box is empty; with text in it, Send queues the message and Stop stays beside
  it. Escape does not stop a task. (Call)
- Stop ends the process and pauses queued messages. The next message continues the same conversation; the app says so.
- Approvals show the complete command or change. Questions support single, several, free text and hidden (secret)
  answers and their expiry.
- The finished answer ends with the list of changed files. **Changes** opens them with their diffs in a panel that can be
  dragged wider or fill the window, with long lines scrolling. Then **Create pull request** (title and text to confirm).
- **Discard changes** exists only for a task with its own worktree, because only there can the app tell the task's work
  from the owner's. It confirms, lists what is thrown away, and has no Undo.
- The title's menu holds branch, folder, rename and delete.
- Terminal-mode and remote tasks started elsewhere open as a plain log with Stop. Companion does not start them.

### 7.5 Model picker
One component with two data sources (bot models; task agents and their models). The closed control shows one short name.
Open: search, then one group per account. A row is the name and at most three plain words. **Thinking** (Auto, Low,
Medium, High) is a separate choice at the bottom, only with the levels that model has. An account that needs sign-in is
one line with the button. A long list (OpenRouter) opens one level deeper. No raw ids, and no warning while models load.
One rule: in a chat the choice is the bot's model from now on, and a short message says so; in a task it applies to that
task.

### 7.6 Apps and skills
Two tabs. Apps: connected ones first with a switch and Manage; "Signed out" offers Sign in; **Add app** opens the
directory with search; a custom connector sits at its end. Per app, one list of its tools with Default / Always ask /
Always allow / Off (Default clears the stored decision; today's switch leaves a hidden "always ask" behind). GitHub is an
ordinary app. An app that runs as a program on this PC says so. Skills: on and off, add from the directory after a preview
that warns about scripts, edit, delete. Sign-in pages open in the browser only for `https`, or `http` on `127.0.0.1`.

### 7.7 Bot's computer
A side panel that can fill the window: the live screen, a line that says who is in control, **Take over / Give it
back**, and Turn off. When the bot asks for help (a login, a CAPTCHA) its row gets the amber mark with the reason in the
chat. If the owner took over on their own, control goes back 2.5 minutes after the panel closes; if the bot asked, it
waits 5 minutes for the owner to start and up to 30 to finish. The panel says this. First use walks through Windows setup
(administrator prompt, possible restart) and the download. The screen arrives as a VNC (RFB) stream inside the pipe, so
Companion needs its own decoder and input encoder.

### 7.8 Automations
A list with name, when it runs and who runs it, a switch, **Run now** and recent runs with their errors. **New
automation** and Change open a chat with a bot, which already can make and change them, with an approval card. An
automation form comes after release 1. (Call: less to build, and easier than a form.)

### 7.9 Settings
Saved at once, one line of help at most, found by search. Existing setting keys stay in use. The same words everywhere:
**Off**, **Ask first** (looks and reads freely, asks before changing anything), **Full access**; for apps also **Always
ask**, because that value exists today.

| Tab | Contents |
|---|---|
| General | Open when Windows starts, motion, voice typing |
| Look | Section 6.2 |
| AI accounts | Claude, ChatGPT, Grok: sign in or out. OpenRouter and API keys. Model for new bots |
| Permissions | New bots on this PC; bots using your apps (`ask`, `write`, `all` as stored today); code tasks; Always allowed, with Remove |
| Notifications | A bot replied, a task finished, something failed; send to my phone, if ntfy is already set up or after a short setup. Questions always notify |
| Help | Version and update, copy support details, open logs, notes saved from the old Home page (only if there are any) |

Custom providers, webhook limits and the model for background work keep their stored values and are changed in Orole OS
until they come over. A stored combination that no simple choice matches is shown as "Custom" and left alone. Lowering a
permission that would switch off phone calls for a bot says so first.

### 7.10 Window and Windows integration
- Custom title bar, remembers size and place, closes to the tray, one running copy per data folder, `orole://open/...`
  links, Ctrl+Alt+Space from anywhere, Windows notifications when the window is not in front.
- **Open when Windows starts** starts Companion hidden in the tray, and Companion starts its service. It replaces the
  existing "Orole OS Daemon" logon task after the owner agrees. Quit closes the app and leaves the service running, as
  today, so automations go on; the tray menu also has "Quit and stop everything", which lists what it would stop. (Call)
- Keys: Ctrl+K search, Ctrl+N new, Ctrl+B sidebar, Ctrl+, settings, Enter send, Shift+Enter new line, Ctrl+Enter send.
  Everything is reachable by keyboard with a visible focus ring, and controls have names for screen readers.

### 7.11 When something is wrong
- The service is not running: the app starts it. If it stops later, a single line at the top says so and the app starts it
  again, up to three times, then offers Try again and Open logs. What was typed is never lost.
- Connection lost and back: refetch what is on screen; events are not replayed. A request that was already sent is never
  sent again by itself, since it may have run: the app checks the result or asks.
- The running service is older than the app (Orole OS started it): the app explains that restarting it stops running
  tasks, bot computers and terminals, lists those, and restarts only on a yes. It asks the old service to stop, waits until
  that process has really ended, and only then starts its own: today a second daemon already changes the database and
  marks running replies incomplete before it is refused. Until the restart, controls the old service cannot serve are
  hidden.
- Each page has a designed empty, loading and error state. Errors say what happened and what to do.

## 8. This PC

### 8.1 What a bot can do
Tools run by the daemon as the Windows user, with no project:

| Tool | Does | Ask first | Full access |
|---|---|---|---|
| look | list a folder, search names, file details, free space | free | free |
| read | read a text file; images for models that see. PDF and Office files are not readable in release 1: the daemon has no reader for them | free in a turn the owner started; otherwise asks | free |
| change | create, copy, move, rename, new folder; edit or replace a file; move to the Recycle Bin | asks | free |
| run | run a PowerShell command | asks | free |
| open | open a document, folder or `http(s)` address; start an installed app | asks | free |

**Off** offers none of these. There is no permanent delete tool. "A turn the owner started" is one made by the owner's own
Send or Regenerate, marked as such by the daemon. The stored author `user` is not enough: hidden setup messages and
phone-call cues have it too. After a turn has read file contents, web fetches, writes through apps, hand-offs to other
bots and opening addresses ask in that turn, so a hidden instruction in a file cannot quietly send it away.

### 8.2 Where it is decided
In the daemon, by a decision function of its own for `pc.*`. Today's engine cannot express this safely: stored rules run
before the auto-approve hook, reads are allowed without consulting it, and rules are `*` patterns.
1. **The level is a hard gate and comes first.** Per bot: `off`, `ask` or `full`; empty, unknown, unreadable, draft or
   archived means off. An old "always allow" can never beat Off. There is no global fallback, only a default used when the
   owner creates a bot.
2. The level is read again for every call, after an approval comes back, and before each item of a plan. Lowering it
   cancels that bot's open questions and stops its running command.
3. The level is changed only by its own method, `chat.bots.setThisPC`, with the expected old value and an explicit
   confirmation for Full. `chat.bots.save` never touches it, as it already does for `pinned`. It is stored outside the bot
   configuration, so saving a bot in the old app cannot change it. Every change is logged, and a rise gives a notification.
4. **It is separate from connected apps.** `botToolAccess`, `toolAccess` and `botAutoApprove` never grant `pc.*`, and
   `thisPC` grants nothing else. Wildcard allow rules are ignored for `pc.*`; any matching deny wins.
5. **The lowest level in the chain counts.** When one bot asks another, or an automation starts a bot, the result is never
   more than the weakest of them. The card says "asked by Research". Full access applies only to turns the owner started;
   unattended turns are treated as Ask first. (Call)
6. Code tasks a bot starts run with Ask first unless that bot has Full access here. Otherwise "Off" would be hollow.

### 8.3 Asking
The card says what will happen in the daemon's own words, built from the checked request, never from the bot's
description. The bot's reason may appear below, marked as such. One plan is one question: moving 389 files shows a summary
per folder and opens to the complete list. The 2,000-byte approval text is too short for that, so approvals get an
optional structured preview, fetched by id.

| Answer | Covers |
|---|---|
| Allow once | this plan or command |
| Allow for this job | further commands of the same kind of tool until the bot's turn ends. Only offered for commands, in turns the owner started |
| Always allow | see below |
| Don't allow | the bot is told |

**Always allow** is a typed grant (bot, tool, kind of scope, exact value), never a pattern. The daemon works out which
scopes are possible and sends them with the question; the app only returns the id of one.
- change: creating, copying, moving and renaming within that folder, with both ends inside it. Replacing or editing
  existing files and the Recycle Bin always ask, like destructive actions today. (Call)
- read: that folder and below.
- run: exactly that command in that folder, compared by hash. Not offered inside a folder the bot may change freely.
- open: that app, that document, or that site. A program or script counts as **run**, not as open.
- Never a whole drive, the user folder itself or a Windows folder. Never places that start code by themselves: Startup,
  shell profiles, Git hooks and settings, editor and agent settings, shortcuts. Those ask every time.

A question waits 30 minutes; other approvals keep 5. After that the step stops and the row says "Chief stopped waiting",
with a button to go on, which checks the plan again. New messages wait meanwhile and the chat says so. Inside an
automation it ends with that step. On a phone call nothing can be approved, so it counts as no, as today.

### 8.4 Doing exactly what was shown
- The whole plan is listed file by file before asking. Each file is checked again (same file, size and time, and content
  for edits) on an open handle just before acting; what changed or appeared meanwhile is left alone and reported. Folders
  are never moved or recycled whole. The existing `internal/files` checks are check-then-use and not enough for this.
- For the Recycle Bin, Windows takes a path and not a handle, so the promise there is "checked immediately before".
- **Never, for look, read and change, at any level:** the known places and file names of browser profiles, Windows'
  credential stores, password managers, SSH, cloud, Git and package-registry credentials, `.env` files, private keys,
  crypto wallets, sign-in files of AI command-line tools, and Companion's data folder. Checked on the real target, for both
  ends of a move, and for everything inside a folder. Files with several hard links and network paths are refused.
  A copy under another name cannot be recognised.
- Commands start with a fixed PowerShell path, no profile and a short list of environment variables, inside a job that
  is set before the first instruction runs. They never run when the service itself is elevated. Stop and the time limit
  end the command and what it started; they cannot undo something it scheduled.
- Every action is logged before it happens, and is refused if that fails; a second entry has the result. Paths, sizes and
  hashes are logged, not contents or output.

### 8.5 What this does not protect against
**A command runs as the owner.** Once a command, a program or a code task runs, it can reach everything the owner can,
including saved passwords, the list above, and the service's own token, with which it could change these permissions. No
setting inside Companion can prevent that. So:
- The text for Full access says it, choosing it needs a confirmation, and each command card has the line "Commands can
  reach everything you can."
- The bar is raised: the connector gateway gets its own token that cannot approve anything or change levels, and those
  methods check which program is calling. This stops accidents and simple tricks, not a determined program.
- Running bots' commands under a restricted Windows identity is the real fix. It is a separate design after release 1,
  since it affects code tasks and connectors too. (Call)

A bot that reads the web and files can also be tricked by hidden text. File contents are fenced as untrusted and section
8.1 makes it ask before sending anything on, but that reduces the risk and does not remove it.

### 8.6 Existing bots
They start at Off. On first start Companion asks once, "Let your bots use this PC?", listing them with Ask first selected,
and applies what the owner confirms. New bots get the default from Settings (Ask first). Imported and draft bots are Off;
the level is never exported. (Call)

## 9. Changes to the Go daemon for release 1

| Change | Why |
|---|---|
| Section 8: the tools, the decision function, levels, typed grants, previews, origin of a turn, gateway token | This PC |
| `chat.compact {id}`: a job of its own kind in the bot's queue that stores no message. `conflict` while the bot works or is on a call; later messages wait behind it; Stop cancels it | Compact |
| `chat.fresh {id}`: stores an empty summary up to the last message | Start fresh |
| `chat.clear` first brings memory up to date with a strict variant that waits for a running pass, handles every message and returns errors; then checks, then deletes. Reports by event | Today a quick clear silently loses it |
| `chat.context {id}`: used (estimate), limit or unknown, message count, last summary with its text, time and kind | Ring and marker |
| Thinking signal in chats for Claude and Grok sign-ins, if the account sends one (test first) | "Thinking" in chats |
| `chat.messages.search {query, botId?, limit}` and loading the page around a message. The index exists | Search |
| Restore an archived bot; `paused` on the bot | Section 7.1; a newly opened app cannot know it today |
| Task `phase`: `thinking`, `running`, `writing`, `waiting` or empty; ask Claude for partial output | Claude tasks cannot show the difference today |
| Task text stream event, at most every 50 ms, not stored | Answers appear as they are written |
| Mark output of Claude's background agents | It is mixed into the main answer today |
| Time limit per method instead of 30 s for all | Sign-in, installs and slow approvals are very likely cut off today (read, not reproduced: test first) |
| `sandbox.stop {botId}` | Turn off |
| Take the pipe or a lock before opening the database; remove the token file only if it is still this daemon's | Section 7.11 |

All are additions, except memory-before-clear, the time limits and the start order. The released Orole OS daemon has no
version check on the database and ignores migrations it does not know, so only additive changes are allowed until Orole OS
is retired.

## 10. What happens to today's features

| | |
|---|---|
| **In release 1** | Chats, memory, tasks with review and pull requests, apps, skills, bot computer, automations (7.8), notifications, voice typing, tray and links, AI accounts, updates (section 13) |
| **Keeps running, managed in Orole OS until it comes over** | Phone calls (setup only; calls work and show in chats), remote machines, plugins, building automations by hand, custom AI providers, terminals, file browser, mail and Drive pages |
| **Gone** | Issues page, home dashboard and statistics, status bar, background scenes, the old themes, density setting |

The second row means the owner still opens the old app for those things. (Call, worth checking.) Where a bot uses one of
them, its settings name the place. The old `dashboard` setting is not touched.

## 11. Technical shape

**Repository.** A Rust workspace in `companion/` in this repository:
- `companion-protocol`: the messages. Tested against JSON samples written by Go tests, so the two sides cannot drift.
- `companion-client`: pipe, sign-on, reconnect, requests, events. No GPUI. One connection, read on its own thread: the
  daemon drops a client that falls 256 messages behind. A trait with a fake for tests.
- `companion-state`: plain Rust state built from snapshots and events (chats, tasks, phases, needs-you). No GPUI, so the
  hard rules are tested without a window.
- `companion-app`: GPUI views, theme, motion, Windows integration behind small traits.

**GPUI.** `gpui-kit` pinned at exactly 0.13.0 with a committed lock file, used only through thin wrappers, styled
completely with our tokens. It brings text input with IME, virtual lists, markdown and diffs. GPUI left Zed's repository
this week and the kit's next release moves to the official crate, so that move is done once, early, on purpose. It needs
Rust 1.100.1, which is not installed here yet; approval of this design includes installing it with rustup beside the
existing versions.

**Step 0, a throwaway trial on this PC, before real screens.** Nobody has built this here yet. It must show: the window
opens on build 22000; the title bar buttons work; typing with accents and IME; a 2,000-message chat with streaming
markdown scrolls smoothly; a press that shifts 1 px and springs; the Home scene at 24 frames a second and its CPU and GPU
use; idle and minimised CPU; build time and size. If the scene costs more than 5% of one core, it gets a coarser grid,
then fewer frames, before Still becomes the default. If a target fails, try the `gpui-fast` variant; if
that fails, stop and come back to the owner with the numbers.

**Targets (Call), measured in a release build on this PC:** usable window within 1 s when the service runs; back from the
tray within 150 ms; switching chats within 100 ms; a key press visible in the next frame or two; idle under 1% of one
core (Home while it moves: under 5%); under 250 MB memory in normal use; the app never waits on the service on its drawing thread.

**Tests.** State and client: unit tests, including reconnects, reordered events, UTF-16 offsets in text events, `null`
lists and unknown fields. Views: GPUI behaviour tests with the fake client. Daemon: Go tests for every change in section
9, with path tricks, races, grants, delegation chains and level changes for This PC: Off against an existing grant, Off while a
card is open, Off in the middle of a plan. Theme reader: tests with broken, hostile and shadcn/ui themes. End to end: the packaged app against a real daemon
in its own data folder, checked by screenshots in light and dark at 960x600, 1280x800 and 150% scaling. Finally a manual
check against a copy of the owner's data, never the original.

## 12. After release 1: the service in Rust

Order (Owner): chats, code tasks, connectors and skills, bot computer, the rest. A Rust service takes over the pipe and
passes whatever it does not handle yet to the Go daemon on a private pipe. Each area moves whole, and at any time only one
of the two writes an area's tables. The protocol and data format stay the same until Go is gone. Permissions move as one
piece, not per area. Each step gets its own design. This document approves only the direction.

## 13. Shipping

- Its own per-user installer, folder, shortcut and uninstall entry. It installs beside Orole OS, uses the same data and
  contains its own newer `orole-daemon.exe`. Only one service runs per data folder (7.11).
- Installing or removing Companion never touches the data folder or saved sign-ins.
- Before its daemon first opens existing data, Companion makes a copy of the database and says where it is.
- `orole://` links point to Companion after the owner agrees on first start. Orole OS takes them back whenever it starts,
  so Companion checks at each start and offers to fix it. Tools that were connected to the old gateway program are synced
  again, and checked before either app is uninstalled.
- Updates use a new release tag series and the existing signing method. No installed Orole OS updates itself today, since
  every release so far is a pre-release, so nothing is lost by a manual first install. Publishing a release is the owner's
  decision each time.
- Orole OS stays in the repository and installable until the owner says Companion has replaced it. Its React and MyGo code
  is removed then, in a separate change.
- The same pull requests update `AGENTS.md`, the changelog, the threat model (a bot's command is now a program running as
  the owner, which it treats as out of scope today), and a decision record replacing 0001.

## 14. Order of work for release 1

1. Trial (section 11).
2. Client, state, theme tokens, window, sidebar, Home.
3. Bot chat with step list, model picker, Compact, Start fresh and Clear, and their daemon changes. Then a simple unsigned
   package with the new daemon, the restart question, the database copy, and a check on a copy of the owner's data.
4. This PC, daemon first, with a separate security review before the switch appears in the app.
5. Code tasks with phases, Stop, approvals, review and pull request.
6. Apps and skills. Settings with the theme editor. AI accounts and first start.
7. Bot computer.
8. Automations, notifications, voice typing, links, autostart, installer, updates.

After step 3 the owner can use it every day, on their real bots and chats, beside Orole OS. Each step is usable and
reviewed on its own.

## 15. Left to the builder

Exact types and module names, how thin the kit wrappers are, layout details the mockup does not show (following its
rules), the wording of step labels per tool, the crates for tray, hotkey, audio capture and VNC decoding (licence checked),
the precise deny list entries in section 8 as long as every named kind is covered and tested, the numbers behind the Home
scene, and time limits per method.
