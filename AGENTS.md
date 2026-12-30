# HyprCode: start here

HyprCode is a fork of MonoCode: a native Rust + GPUI desktop app that drives
coding agents such as Claude Code and Codex.

Every session, in this order:

1. Use the `hypr-start` skill. It says how to pick a task and when to stop.
2. Read the task in `docs/ROADMAP.md`.
3. Use the skill for that kind of work, then `hypr-verify` before saying it is done.

Skills are in `.agents/skills/<name>/SKILL.md`. If your tool does not load
skills by itself, open the file and follow it.

| Work | Skill |
| --- | --- |
| Start, or feel lost | `hypr-start` |
| Split a big task | `hypr-plan` |
| Find the right file | `hypr-map` |
| Screens, buttons, settings | `hypr-gpui` |
| Logic, storage, files, Git | `hypr-core` |
| Claude Code, Codex and other agents | `hypr-provider` |
| Names, ids, data folders, credits | `hypr-rebrand` |
| Landing page | `hypr-landing` |
| Something fails | `hypr-debug` |
| Before saying "done" | `hypr-verify` |

## Rules that always apply

- Work only in `crates/`, `scripts/`, `host/`, `site/` and `docs/`. `src/` and `src-tauri/` are the old app: read them, do not change them.
- Do not edit `vendor/` unless the task names it.
- Never open, move or change MonoCode's own data. Save new files under `app_data::directory()`.
- Never read, print, store or send an agent's login credentials.
- Never delete or weaken a test to make it pass.
- Do not add a dependency, commit, push or deploy unless the owner asked.
- Keep every notice in `LICENSE` and `NOTICE`.
