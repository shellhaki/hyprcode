# HyprCode roadmap

HyprCode is a native desktop home for coding agents. It drives the agents you
already have, gives them machines to work on, and lets them pass work to each
other. It is a fork of [MonoCode](https://github.com/hardbeat920/monocode) (MIT).

It is a project for fun. We build what we want to use, not a feature race.

## Decisions

| Topic | Decision |
| --- | --- |
| App | The native Rust + GPUI app: `crates/monocode-core` and `crates/monocode-gpui` |
| Old app | `src/` and `src-tauri/` (React/Tauri) are reference only. No new work there |
| Names | Users see "HyprCode". Crate, module and `MONOCODE_*` variable names stay, so upstream fixes still merge |
| Cots | MonoCode's "Monos", long-lived agents you message like a teammate, are called "Cots" on screen (owner, 2026-12-29). Code, saved data and file names keep `mono`, so upstream fixes still merge |
| Source | Public since 2026-12-30 at https://github.com/shellhaki/hyprcode, MIT. There is no release yet |
| History | The public history starts on 2026-12-30 with one commit. To take a fix from MonoCode, use `git cherry-pick`, never `git merge`: a merge brings its whole history back |
| Subscriptions | We run the user's own installed CLI. We never offer Claude sign-in, or read, store or forward its credentials |
| Site | Static page in `site/`, separate from the app |
| v0.1 | Set by the owner on 2026-12-31. Besides Phase 3 it includes: the browser (4.9), pull request care (5.3), Office files and PDF (5.5), the skills marketplace (4.5) and control of Mac apps (5.7) |
| 0.1.0 first | On 2026-12-31 the owner chose to release what works as 0.1.0 the same evening. Whatever is left of the v0.1 list comes in the versions after it |
| First platform | macOS on Apple Silicon |

## How to use this file

- Take the first unticked task whose "Needs" are all ticked. One task at a time.
- A task marked **Plan first** is too big to build directly. Use the `hypr-plan` skill to split it.
- Tick a task only when its "Done when" is true and the `hypr-verify` skill passed.

## What the base already does

Do not rebuild these. Found in the code on 2026-12-29; not yet tested by us.

| Feature | Where |
| --- | --- |
| 11 agent CLIs | `crates/monocode-core/src/provider/` |
| Handoff when switching agent in a chat | `crates/monocode-core/src/response.rs`, `crates/monocode-gpui/src/runtime/handoff.rs` |
| Orchestrator plans and workers (one agent and model per plan) | `crates/monocode-core/src/orchestration.rs` |
| `/operator`: an agent starts sessions, picking agent and model | `crates/monocode-core/src/app_access.rs`, `docs/agent-access.md` |
| Remote machines over SSH | `crates/monocode-core/src/remote/`, `host/` |
| Interactive charts and drawings in chat | `crates/monocode-core/src/visual.rs`, `docs/native/visuals.md` |
| MCP and skills settings | `crates/monocode-core/src/mcp.rs`, `crates/monocode-core/src/skills.rs` |
| Git changes, worktrees, pull requests | `crates/monocode-core/src/scm.rs`, `crates/monocode-core/src/git.rs` |
| Task steps in chat, with done, doing and waiting marks | `crates/monocode-core/src/tool/tasks.rs`, `crates/monocode-gpui/src/transcript/tasks.rs` |
| Question card over the message box: one or many choices, typed answers, skip | `crates/monocode-core/src/provider/questions.rs`, `crates/monocode-gpui/src/questions.rs` |
| `/btw`: side questions that do not disturb the main chat (not for fx, Hermes or Antigravity) | `crates/monocode-gpui/src/conversation/btw.rs` |
| Phone link. The phone app itself was removed on 2026-12-30; MonoCode still has it | `crates/mobile-link/` |
| Lanes layout: agents side by side, with live strips (ours, 2026-12-30) | `crates/monocode-gpui/src/shell/lanes.rs` |
| Spawned and orchestrated agents as branches, in Lanes only (ours, 2026-12-30) | `crates/monocode-gpui/src/conversation/subagents.rs`, `shell/lanes.rs` |
| Messaging an agent while it works (Steer), and `/btw` side questions | `crates/monocode-core/src/provider/follow_up.rs`, `crates/monocode-gpui/src/conversation/btw.rs` |

## Phase 1: landing page

- [x] **1.1 Look and words.** Pick logo, colours, type and page copy.
  Done when: `site/DESIGN.md` records them and the owner has approved.
- [x] **1.2 Build the page.** Needs 1.1. Skill: `hypr-landing`.
  Done when: it works at 375 px and 1440 px, by keyboard, and with reduced motion.
- [x] **1.3 "Tell me when it is out" form.** Needs 1.2. Stores an email address and nothing else.
  `site/worker.js` answers `POST /api/notify` and saves to a Cloudflare D1 table with one column. Run it with `npm run dev` in `site/`, and test it with `npm test` there.
  Done when: a valid address is saved once, a bad one shows an error, and repeats do not duplicate.
- [x] **1.4 Publish.** Needs 1.3. Live since 2026-12-29, at https://hyprcode.tech since 2026-12-31.
  Worker `hyprcode`, D1 database `hyprcode-waitlist`. New people get one hello email with a "leave the list" link, sent as `hyprcode@envisecrets.com` through Envi's Resend account, at most 50 a day (`site/mail.js`).
  When the owner has added the domain: turn on "Always Use HTTPS" for it, change `og:image` in `site/public/index.html`, and deploy. Keep `workers_dev = true`: links in emails already sent use that address.
  Done when: the domain loads over HTTPS and the form works there.
- [ ] **1.5 Release email.** Needs 3.5. Nothing sends it yet. It needs the "leave the list" link from `site/mail.js`, and a list larger than the Resend plan's daily limit must go out over several days.

## Phase 2: make the fork HyprCode

Skill for all of these: `hypr-rebrand`. Finish 2.1 to 2.3 before anyone runs a release build.

- [x] **2.1 Own data folder.** The store also refuses to open MonoCode's folders.
  Done when: dev and release builds use HyprCode folders, a test proves the paths, and an installed MonoCode's data is untouched.
- [x] **2.2 Own app identity.** App id `com.hyprcode.app`, name `HyprCode`, keychain service `com.hyprcode.mobile`.
  Done when: HyprCode and MonoCode run side by side as two apps.
- [x] **2.3 No MonoCode updates.** Update checks and buttons stay hidden until a build has our own feed and key.
  Done when: updates are off until we have our own feed and signing key.
- [x] **2.4 Visible name, icon and links.** One exception, until 2.6: the real folder name `~/.monocode-host` in the remove-machine help. Links are in `crates/monocode-core/src/links.rs`.
  Done when: no screen or menu says MonoCode, except credits.
- [x] **2.5 Credits.** Keep `LICENSE` and `NOTICE`; add an About line crediting MonoCode.
  Done when: both files keep every original notice and About shows the credit.
- [ ] **2.6 Own remote host.** Until this is done, `links::REMOTE_MACHINES` is `false` and nothing in the app leads to remote machines or phones. Plan, approved by the owner on 2026-12-31: [`docs/plans/2.6-remote-host.md`](plans/2.6-remote-host.md). The SSH installer downloads MonoCode's host package, although the app now calls it HyprCode Host. Also change `host/`, and the `~/.monocode-host` help text.
  Done when: the folder, port, service name and download address are ours. **Plan first.**
- [x] **2.7 Glass and themes.** Needs 1.1. Values are in `site/DESIGN.md`. Plan, all 9 steps done: [`docs/plans/2.7-glass-and-themes.md`](plans/2.7-glass-and-themes.md).
  Afterwards, replace the faint app drawing behind the landing page with a real screenshot.
  The themes are in `crates/monocode-gpui/src/settings/glass_themes.rs`; `configure_project` in `theme.rs` paints them.
  Done when: a new install opens in Black, all six themes and a picked colour work live, choices survive a restart, and tests prove the contrast rule.

## Phase 3: v0.1

- [ ] **3.1 Baseline.** Needs 2.2. Use Claude Code and Codex through the app for a real task.
  Done when: problems found are listed in this file as tasks.
  Started 2026-12-30 in a private copy of this repo: Claude Code on the release email (1.5), Codex on the old name in `docs/`. Both start, run side by side and ask for approval. Neither task is finished yet.
  Problems found so far:
  - [x] **Approval pop-up hid the command.** The corner card now previews the command or file, escapes hidden characters and shortens long text at a character boundary.
  - [x] **Claude approvals showed raw JSON.** Simple requests show the value and description. Extra fields keep the complete JSON visible.
  - [ ] **Codex asks before reading a file.** In "Supervised" every `cat` needs a click, and Codex has no "Allow for this session" (`can_remember` in `crates/monocode-core/src/provider.rs`).
  - [x] **Waiting command shown as run.** Pending work now says “Waiting for approval” until the request is answered.
  - [ ] **Model search misses other agents.** Searching "sonnet" in the model picker on a Codex chat says "No matching models". Search all agents (`crates/monocode-gpui/src/pickers.rs`).
  - [ ] **Agent icons need a mouse.** The icons in the model picker cannot be reached with the keyboard.
  - [x] **Model name changed after sending.** Match the resolved Claude ID to the catalog alias so “Opus 5.6 High” keeps its name and effort.
  - [x] **High processor use during work and approvals.** Decorative loops share a clock capped at about 12 frames per second. They rest when hidden, waiting for input or using Reduce Motion. Simulated redraw counts cover working, waiting and idle. Live CPU measurements still need a release build.
  - [x] **Cached controls vanished from accessibility.** GPUI rebuilds accessible nodes and handlers while assistive technology is active.
  - [x] **Composer ignored accessibility edits.** The composer now handles SetValue and ReplaceSelectedText through the normal editing path.
  - [ ] **Check macOS dictation end to end.** The pinned `accesskit_macos` 0.26.3 adapter forwards AXValue but has no explicit AXSelectedText setter. Verify native selected-text replacement with a dictation client.
  - [x] **Segmented controls had no press action.** All Settings segments now expose a button and invoke the same change handler for an accessibility press and a click.
- [ ] **3.2 Workers on different agents.** An orchestrator plan can name an agent and model per task.
  Done when: one plan runs a Claude worker and a Codex worker, and old plans without the fields still load. **Plan first.**
- [ ] **3.3 Shared project context.** A short, editable note that every agent in a project receives, plus reports from finished workers.
  Done when: a fact saved in one agent's session is used by another agent's new session. **Plan first.**
- [ ] **3.4 Remote machine, start to finish.** Needs 2.6.
  Done when: a session on a Linux machine survives closing the laptop app.
- [ ] **3.5 Release.** Needs 2.1 to 2.7, 3.1 to 3.4, 3.6 to 3.10, 4.5, 4.9, 5.1, 5.3, 5.5 and 5.7. Mac and Linux, installed with one `curl` command, then make the source public.
  Apple notarization comes later. Until then the page offers the command, not a Mac download: a browser download that is not notarized gets blocked by macOS.
  Also: set `REPOSITORY` and `WEBSITE` in `links.rs`, choose our own version number (the app still says 0.16.0, which picks the remote host package until 2.6), write `crates/monocode-gpui/CHANGELOG.md`. GitHub already builds every change for macOS, Linux and Windows (`.github/workflows/native.yml`).
  Done when: a clean Mac and a clean Linux desktop install and open it, and a secrets scan of the full Git history is clean.

- [ ] **3.6 Live task steps.** The owner likes how Claude Code shows its steps. The base has a task list, but it scrolls away with the chat and the mark for the current step does not move.
  Keep one list in view above the message box while the agent works: a spinner on the current step, a tick when done, a dashed circle when waiting. It can be folded, and it goes away when the work ends.
  Also read Claude Code's `TaskCreate` and `TaskUpdate` tools. The base only knows whole-list tools such as `TodoWrite` and `update_plan`.
  Done when: a Claude session and a Codex session each show one list that updates in place, the spinner stops when the turn stops or fails, and it stands still when the system asks for less motion.
- [ ] **3.7 Questions and `/btw`, tried out.** Needs 3.1. Both exist already, so use them before changing anything.
  Done when: a question from Claude and one from Codex are answered in the card, `/btw` answers while the main agent keeps working, and anything that feels worse than Claude Code is listed here as a task.
- [x] **3.8 Install command.** `install.sh`, read from GitHub until HyprCode has a domain. Tested on macOS: first install, repeat install and a wrong checksum. **Not tested on Linux.** Needs 2.2 and 2.4. One command for Mac and Linux: `curl -fsSL https://<domain>/install.sh | sh`. **Plan first.**
  It finds the system and chip, downloads the right build, checks its signature or checksum, installs without `sudo` where possible, then opens the app. Running it again updates the app and keeps all chats and settings.
  It must stop with a clear message on an unsupported system, and never leave a half-installed app or replace a working one with a broken download. On a machine with no screen it installs without opening the app.
  This needs a Linux desktop build, so the Linux half of 4.8 moves here.
  Done when: a first install, a repeat install and a failed download are each tested on Mac and Linux, and `shellcheck` passes.
- [x] **3.9 Updates inside the app.** Needs 2.3 and 3.8. The app shows a notice when a new version is out; one click installs it and restarts. The install command stays as the second way.
  Start from `crates/monocode-core/src/app_update/`. It needs our own feed and signing key. The owner keeps the key; losing it means installed apps can no longer update.
  Done when: an old build updates itself to a new one with chats intact, does not restart while an agent is working unless you agree, and refuses a wrongly signed update.

- [ ] **3.10 A first screen of our own.** With no chats, the app still looks like MonoCode. Show Lanes from the first second: empty lanes, each with an agent you can pick.
  Done when: a new install with no chats cannot be mistaken for MonoCode, a person can open a project and start two agents from that screen, and the text is right when no project is open.
  - [x] **Paste an image on the first screen.** Stage the picture with the draft and move it into the chat when Send creates the session.

## Phase 4: after v0.1

Each one needs a plan before any code.

- [ ] **4.1 The agent's own computer.** Needs 3.4. The agent works on its own machine and asks before touching yours. Two choices (owner, 2026-12-29):
  - **Your machine, free:** connect a server you already have. This is 3.4.
  - **Our machine, paid:** we run it. Each agent gets its own small virtual machine with its own kernel, so one agent cannot reach another agent, another customer or our servers. Containers that share one kernel are not enough.
  Decide first: rent isolated machines from a provider or run our own servers; how to charge (per hour used, monthly, or both) with a spending limit; and what each agent company allows for hosted sign-in. Paying us covers the machine, not the agent plan.
  Safety: stop idle machines, limit outgoing network to prevent abuse, keep each customer's code and keys only on their machine, and delete everything when they ask.
  Smallest first step: one agent on one rented isolated machine, used only by the owner, with the real cost written down.
- [ ] **4.2 Diagram tool.** Agents create and edit Excalidraw files, opened in a side pane.
- [ ] **4.3 Document tool.** Agents create documents people can edit and export.
- [ ] **4.4 Easier MCP.** Paste a link or config, check that it connects, use it in every agent.
- [ ] **4.5 Skills marketplace.** **In v0.1.** Browse, install and publish. Skills can run code, so publishing needs identity, pinned versions, a visible file list, reporting and takedown first.
- [ ] **4.6 Phone.** Bring back MonoCode's `mobile/` app, rebrand it and run our own connection service.
- [ ] **4.7 CLI.**
- [ ] **4.8 Windows build.** A normal `.exe` installer. Linux moved to 3.8.
  Decide first: code signing. Without it, Windows SmartScreen warns people.
- [x] **4.9 Browser tool.** Done in 0.1.1 on a Mac: open, read, click, type, scroll, screenshot and page widths. Only the agent opens it (owner, 2026-12-31). Left: the console and the network list. A browser pane beside the chat. The agent can open pages, scroll, click, type, read text and take screenshots, for example to test the site it is building. You can watch, take over or stop it.
  One tool for every agent, offered through MCP. `crates/monocode-gpui/src/monos/html.rs` already shows a macOS web view, but it blocks all websites on purpose, so keep that one as it is and build a separate pane.
  Decide first: the engine (the macOS web view, or a separate Chromium), and how it works on Linux and remote machines.
  Safety: separate from your own browser and its logins; ask before each new site; ask before sending, buying or deleting; treat text on a page as information, never as instructions to the agent.
  Smallest first step: open a localhost page, scroll it and take a screenshot.
- [ ] **4.10 Apple notarization.** Needs a paid Apple Developer account. Then the page can also offer a normal Mac download.
- [ ] **4.11 Message a Cot from WhatsApp or Telegram.** Needs 3.4, and 4.1 if we host the machine. You text a Cot from your phone, it works on a remote machine, then replies in the same chat.
  Why it waits: the Cot must stay online while your computer is off, so it needs a remote machine first.
  Smallest first step: Telegram only, one Cot, on the user's own server. A Telegram bot is simpler to set up than WhatsApp.
  Decide first: which WhatsApp route to use and its current rules and price (check the official docs then), and whether our servers ever see the messages.
  Safety: only phone accounts the owner has linked can talk to a Cot; anyone else gets no reply. A message from a chat app can run code on the machine, so risky actions still ask first, and the owner can unlink a chat at any time. Keep bot tokens in the keychain, never in chats or logs.

## Phase 5: one toolbox for every agent

Goal (owner, 2026-12-30): an agent inside HyprCode can do as much as possible of
what the Claude desktop app offers, and it works the same for every agent.

Tools are built once, in the app, and offered to every agent through MCP. The
channel exists: `crates/monocode-core/src/visual_bridge.rs` already gives a
built-in tool to Claude, Codex, OpenCode and the ACP agents, for one session at
a time and without touching the user's own MCP settings.

### What is there and what is missing

Read from the code on 2026-12-30. "Agent" means Claude Code and Codex bring it
themselves, and HyprCode only has to show it well.

| Feature | Today | Task |
| --- | --- | --- |
| Read, write, edit, search, shell | Agent | none |
| Web search, page reading, subagents | Agent | none |
| Skills, plugins, MCP | Agent, plus settings pages | 4.4, 4.5 |
| Git, worktrees, open a pull request | Have it | none |
| Diff, files, history, terminal, split view | Have it, for people | 5.2 lets agents use them |
| Start, message, list and archive sessions | Have it, only after `/operator` | 5.2 |
| Charts, diagrams, interactive visuals | Have it | none |
| Schedules and event triggers | Have it, in Automations | 5.2 lets agents set them |
| Memory | Cots only | 3.3 |
| Artifacts: saved pages | Cots only, no web access | 5.6 |
| Desktop and phone notifications | Have it, sent by the app | 5.2 lets agents send one |
| Browser pane | Missing | 4.9 |
| iOS Simulator | Missing | 5.4 |
| CI status and auto-fix | Missing | 5.3 |
| Code review and security review as buttons | Missing | 5.3 |
| Word, Excel, PowerPoint, PDF | Missing | 5.5 |
| Shared documents with comments | Missing | 4.3 |
| Google Drive, Pinterest and similar | Through their own MCP servers | 4.4 |
| Control Mac apps | Missing | 5.7 |
| Control your own Chrome | Missing | 5.8 |
| Language server lookups, notebooks | Missing | 5.9 |
| Sessions in the cloud | Missing | 4.1 |

### Tasks

Each one needs a plan before any code. Build them in this order.

- [x] **5.1 The toolbox.** Plan approved 2026-12-30: `docs/plans/5.1-toolbox.md`. The owner verified all six `send_file` cases on 2026-12-31. Claude and Codex passed Always, Never and Ask, with both Ask answers after more than six minutes. Turn the visual bridge into one built-in server that can hold many tools. Each tool has a switch in Settings and a permission: always, ask, or never.
  Keep `monocode_visual` working. A tool must know which session called it, stop when that session stops, and never run without a live turn.
  Safety: the permission check is in the app, not in the agent, because some agents skip their own prompts in "Full access".
  Done when: one small new tool, "send a file to the chat", works from Claude and from Codex, asks when set to ask, and is refused when set to never.
- [ ] **5.2 The app's own panes as tools.** Needs 5.1. Open a file at a line, show a diff, read a terminal tab, run a command in a visible tab, split the view, start a session, set a schedule, send a notification.
  Most of the actions exist in `crates/monocode-core/src/app_access.rs`; this offers them without typing `/operator`.
  Safety: starting sessions costs the user's plan, so it asks first and has a limit per turn.
- [ ] **4.9 Browser tool** comes here. It is the most useful missing one: the agent can look at the site it builds. Then add phone and tablet sizes, the console and the network list.
- [ ] **5.3 Pull request care.** **In v0.1.** Show CI results on the pull request card, with a "Fix it" button that gives the failed log to an agent. Add "Review" and "Security review" buttons. Never merge without the user.
- [ ] **5.4 iOS Simulator pane.** Needs 5.1, macOS and Xcode. Build, launch, tap, type, screenshot and read the screen, with a live view beside the chat.
- [ ] **5.5 Office files and PDF.** **In v0.1.** Show Word, Excel, PowerPoint and PDF files in the file pane. Making them can start as skills, since agents can already run the scripts.
- [ ] **5.6 Pages.** Give every agent the pages that Cots have. Publishing one on the web is a second step: it needs hosting, private by default, and a way to take a page down.
- [ ] **5.7 Control Mac apps.** **In v0.1.** Needs 5.1. macOS asks the user for Accessibility and Screen Recording permission.
  Safety: allow one app at a time, no password managers or banking apps, a visible "agent is using this app" mark, and one key that stops it.
- [ ] **5.8 Your own Chrome.** Needs 4.9. An extension of our own, because it works inside the user's real logins. Ask for each site.
- [ ] **5.9 Code lookups and notebooks.** Go to definition, find uses and errors from a language server, and editing notebook cells.
