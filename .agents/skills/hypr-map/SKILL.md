---
name: hypr-map
description: Find where something lives in the HyprCode code. Use before editing when you do not know the file, or need to trace a feature from screen to storage.
---

# Find the code

Screens live in `crates/monocode-gpui/src`. Everything without a screen lives in
`crates/monocode-core/src`. Core never imports GPUI.

| Looking for | Open (under `crates/`) |
| --- | --- |
| Startup, command-line options | `monocode-gpui/src/main.rs` |
| Data folders | `monocode-core/src/app_data.rs` |
| Main window and tabs | `monocode-gpui/src/shell.rs`, `monocode-gpui/src/shell/` |
| A chat: sending, stopping, status | `monocode-gpui/src/conversation.rs`, `monocode-gpui/src/conversation/` |
| Drawing messages | `monocode-gpui/src/transcript.rs`, `monocode-gpui/src/transcript/` |
| Text box | `monocode-gpui/src/input.rs` |
| Background work for a chat | `monocode-gpui/src/runtime.rs`, `monocode-gpui/src/runtime/` |
| Settings list and pages | `monocode-gpui/src/settings/model.rs`, `monocode-gpui/src/settings/pages/` |
| Colours, icons, shared buttons | `monocode-gpui/src/theme.rs`, `monocode-gpui/src/settings/widgets.rs` |
| Menus and About links | `monocode-gpui/src/app_menu.rs` |
| Agent CLIs | `monocode-core/src/provider.rs`, `monocode-core/src/provider/` |
| Agent names and ids | `monocode-core/src/provider/kind.rs` |
| Saved chats | `monocode-core/src/store.rs`, `monocode-core/src/store/` |
| Handoff text | `monocode-core/src/response.rs` |
| Orchestrator | `monocode-core/src/orchestration.rs`, `monocode-gpui/src/shell/orchestration.rs` |
| Actions agents can call in the app | `monocode-core/src/app_access.rs`, `monocode-core/src/mono/api.rs` |
| SSH machines | `monocode-core/src/remote/`, `../host/` |
| MCP, skills | `monocode-core/src/mcp.rs`, `monocode-core/src/skills.rs` |
| Git | `monocode-core/src/git.rs`, `monocode-core/src/scm.rs` |
| App updates | `monocode-core/src/app_update/` |

## Search recipe

1. Search for words visible on screen: `rg -n "MCP connections" crates/monocode-gpui/src`
2. Find the function around the match, then its callers: `rg -n "mcp_page\(" crates`
3. Find the core function it calls, then that function's tests: `rg -n "mcp_add\(" crates`
4. Stop when you can write the path as `screen -> handler -> core function -> storage`.

Some files are huge (`shell.rs` has over 13,000 lines). Never read them whole.
Use `rg -n "fn name" <file>`, then read about 80 lines around the match.

`rg` with no path also searches the old app in `src/` and `src-tauri/`. Always pass `crates`.

No `rg` installed? Use `grep -rnE "pattern" crates/monocode-core/src crates/monocode-gpui/src`.
