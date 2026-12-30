---
name: hypr-verify
description: Prove a HyprCode change works before calling it done. Use after every code change and before ticking a roadmap task.
---

# Verify

Run from the repo root. Start small, then widen.

```sh
# 1. Compile
cargo check --locked --manifest-path crates/monocode-gpui/Cargo.toml -p monocode-core -p monocode-gpui --profile native-dev

# 2. Your test (use -p monocode-gpui for UI, and add: -- --test-threads=1)
cargo test --locked --manifest-path crates/monocode-gpui/Cargo.toml -p monocode-core --profile native-dev <test_name>

# 3. Everything, before ticking a task
npm run native:check
```

| Changed | Also run |
| --- | --- |
| `scripts/` | `npm run native:test:dev` |
| `host/` | `npm ci`, then `npm run test:host` |
| `site/` | the checks in `hypr-landing` |
| Only Markdown | check that every path and command you mention exists |

"running 0 tests" means the name was wrong. That is not a pass.

## Look at it

For a visible change, run `npm run native:dev` and use the feature. Compiling does
not prove it looks right. This command starts the app and keeps running; it has no
`--help`. If you cannot see the screen, say so and list what the owner should click.

## Read your own diff

`git diff`, then ask:

- Is every changed line needed for this task?
- Does it meet each part of "Done when"?
- What happens on empty, slow, cancelled, failed, and old saved data?
- Any secret, personal path, leftover log or commented-out code?
- Would my test fail if I removed my change?

## Report

```
Done: <what changed for the user>
Files: <paths>
Proved by: <commands and their real results>
Not checked: <anything, or "nothing">
Next: <task id>
```

Never write "should work". If a check failed or was skipped, say which. If it
failed before your change too, show that.
