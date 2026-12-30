---
name: hypr-debug
description: Find the cause of a HyprCode failure before changing code. Use for compile errors, failing tests, crashes, freezes and wrong behaviour.
---

# Debug

Do not edit until step 4.

1. **Repeat it.** Write the exact command or clicks, what happened and what should happen.
2. **Read the first error,** not the last. Later errors are often caused by it.
3. **Narrow it.** Run one test. Find the last point where the data is right and the first where it is wrong.
4. **Write one sentence:** "It fails because ___, and I know because ___." If you cannot fill in the second blank, keep looking.
5. **Test the idea** with the smallest change or one log line.
6. **Fix the cause.** Add a test that fails without the fix.
7. Remove logs you added. Use `hypr-verify`.

Keep a list of what you tried. Undo a failed attempt before the next one. After three, stop and ask.

## Common cases

| Symptom | Look at |
| --- | --- |
| Screen does not update | missing `cx.notify()` |
| Work stops halfway | `Task` was dropped; keep it in a field or `.detach()` |
| App freezes | file, process or lock work on the UI thread |
| Works in terminal, not in the app | apps opened from Finder have a short `PATH`; see `resolve` in `provider.rs` |
| UI tests fail only together | run with `-- --test-threads=1` |
| Build says `zed-scap` is prohibited | a dependency change brought it back; undo that change |
| Build fails with no space left | show the owner the size of `target`; ask before deleting |
| Lock file error with `--locked` | a manifest changed; do not drop `--locked` without a reason |

Set `MONOCODE_NATIVE_TRACE=1` for extra agent output. It may contain private text, so do not paste it anywhere.
