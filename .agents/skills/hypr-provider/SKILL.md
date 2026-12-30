---
name: hypr-provider
description: Work on how HyprCode drives Claude Code, Codex and other agent CLIs. Use for streaming, resume, stop, approvals, models, handoff and new agents.
---

# Work on an agent connection

An agent connection starts the user's installed CLI, sends a `Request`, and turns
its output into `Event` values. Both types are in `crates/monocode-core/src/provider.rs`.

| Agent | Protocol | Code |
| --- | --- | --- |
| Claude Code | stream-json | `provider.rs` |
| Codex | app-server | `provider.rs` |
| OpenCode | HTTP and server events | `provider/opencode.rs` |
| Cursor, Grok, Antigravity, fx, Hermes, Devin | ACP | `provider/acp.rs` |
| Pi, omp | RPC | `provider/pi.rs` |

## Credentials: hard limits

- Run the unmodified CLI. The user signs in through that CLI's own flow.
- Do not add a Claude sign-in screen, or read, copy, store or send its login token.
- Do not send a user's subscription traffic through our servers.
- Do not log prompts, tokens or environment variables.

If a task seems to need one of these, stop and ask the owner.

## Steps

1. Get a real sample of the output, or find the nearest existing test sample. Do not guess the format. Remove personal data.
2. Write a test from that sample to the expected `Event` list.
3. Change the parser. Ignore unknown fields and event types; never crash on them.
4. Check the full life of a turn below.

## A turn must handle

- text arriving split anywhere, including inside a multi-byte character
- stop during output, with the child process gone afterwards
- resume after the app restarts
- an approval or question that is answered, denied, or left open when stopped
- the CLI missing, signed out, out of usage, or crashing: a clear message, never an endless spinner

`run` blocks. Call it only from a worker, never from a view.

## Handoff

Switching agents in a chat already works through `runtime/handoff.rs` and
`handoff`, `choose_handoff_brief` and `wrap_handoff_prompt` in `response.rs`.
Extend these. Do not write a second system.

Live checks cost the owner usage. Ask before running one, and use a temporary project.
