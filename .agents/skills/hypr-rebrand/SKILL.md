---
name: hypr-rebrand
description: Change MonoCode names, ids, data folders, update settings or credits to HyprCode safely. Use for all roadmap phase 2 tasks.
---

# Rebrand safely

**Never run a repo-wide find and replace.** Some names are saved in databases,
keychains and protocols, and replacing them loses data or breaks connections.
Change one group below at a time.

## Danger: the owner may have MonoCode installed

HyprCode has its own data folders since task 2.1. `refuse_monocode()` in
`monocode-core/src/app_data.rs` stops the store from opening MonoCode's. Never
remove or weaken that check.

## Groups

| Group | Where to look (under `crates/`) |
| --- | --- |
| Data folders (done) | `monocode-core/src/app_data.rs`. For a new file, use `app_data::directory()` |
| App id (done) | `APP_ID` in `monocode-core/src/app_update/mod.rs`, repeated in `scripts/`. A test compares them |
| Keychain (done) | `com.hyprcode.mobile` in `monocode-core/src/mobile/host.rs` |
| Updates (off) | `feed()` in `monocode-gpui/src/notifications/updater.rs`. Off unless a build gets both our address and our key |
| Remote host | `.monocode-host`, port 3774 and the download address in `monocode-core/src/remote/`, plus `../host/` |
| Links and credit (done) | `monocode-core/src/links.rs`. Set `REPOSITORY` when the source is public: it turns on the GitHub menu items and the star prompt |
| App icon (done) | `monocode-gpui/icon/`, made from `site/logo/hare.svg`. After changing `AppIcon.icon`, rebuild `Assets.car` with `xcrun actool` |
| Monos are "Cots" on screen (done) | Text only. Types, files, saved row names such as `mono-card`, and the agent tool names keep `mono`. New screen text says Cot |
| Release notes in the app (done) | `monocode-gpui/CHANGELOG.md` |
| Visible words (done) | `rg -n '"[^"]*Mono[Cc]ode[^"]*"' crates/monocode-gpui/src crates/monocode-core/src` |

Use these values so every task agrees:

| Thing | Value |
| --- | --- |
| Name | `HyprCode` |
| Release data | `HyprCode/hyprcode.db` in the platform's app data folder |
| Dev data | `HyprCode Development/` in the same place |
| Remote folder and port | `~/.hyprcode-host`, 3784 |
| App id | `com.hyprcode.app`. Never change it after the first release |

## Leave unchanged

- crate, folder and module names, and `MONOCODE_*` variables
- the program file `monocode-gpui`: agents call it by that name, and saved chats contain it
- `Monocode Native.app` inside tests of old saved commands
- `LICENSE`, `NOTICE`, everything in `vendor/`, `src/` and `src-tauri/`
- tags and field names inside messages or saved data, such as `<monocode_orchestration>`
- links in tests, unless the test checks the thing you changed

## Steps

1. List every match for one group. Mark each: change, keep, or unsure. Ask about unsure.
2. Write or update a test for the new value.
3. Change the group. Update scripts that repeat the value: `scripts/bundle-native-macos.sh`, `scripts/package-native.mjs`, `scripts/native-release.mjs`.
4. Search again. Every remaining match must be on the keep list.

Reading old MonoCode chats later must be an explicit "Import" that opens the old
database read-only. Never move or edit it.
