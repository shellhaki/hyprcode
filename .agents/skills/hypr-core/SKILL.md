---
name: hypr-core
description: Change HyprCode logic that has no screen, such as storage, files, Git, skills, MCP and orchestration in monocode-core. Use for any non-UI Rust work.
---

# Change core logic

`crates/monocode-core` must not depend on GPUI or Tauri.

## Steps

1. Find the existing function and its tests. Many test modules sit at the bottom of the same file or in `tests.rs` beside it.
2. Write a test that fails for the reason you expect. Run only that test.
3. Make the smallest change that passes it.
4. Add tests for bad input and for one edge: empty, very long, missing file, or cancelled.
5. Check every caller: `rg -n "function_name\(" crates`

```sh
cargo test --locked --manifest-path crates/monocode-gpui/Cargo.toml -p monocode-core --profile native-dev <test_name>
```

## Rules

- Return `Result<T, String>` with a message a person can act on, like the code around it. No `unwrap()` on input, files or network.
- Take paths as arguments so tests can use a temporary folder. Tests never touch the home folder, real accounts or the network.
- Run programs with `Command` and separate arguments. Never build a shell string from user text.
- Check that a path stays inside its project before writing. See `validate` in `orchestration.rs`.
- Limit sizes of anything that comes from an agent, a file or the network.

## Saved data

Old saved data must keep loading.

- New field on a saved struct: add `#[serde(default)]`, and test loading JSON without the field.
- Never rename or reuse a saved field or enum value.
- A database table or column change needs the owner's approval first.
