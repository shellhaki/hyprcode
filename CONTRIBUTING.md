# Contributing

HyprCode is a work in progress and a project for fun. Bug reports, small fixes and ideas are welcome. Things change fast, so open an issue before you start something large.

## Get it running

You need Node.js 22+, a current stable Rust toolchain, and at least one agent CLI that is installed and signed in. On macOS you also need Xcode. HyprCode is tested on macOS with Apple Silicon, and works on Windows 11. Linux is untested, so fixes for it are very welcome. See [provider setup](docs/providers.md).

```sh
npm run native:dev
```

This opens the app with its own development data. See the [native guide](docs/native/README.md) for more.

## Where things live

- `crates/monocode-core`: everything without a screen, such as agents, storage and Git.
- `crates/monocode-gpui`: the app itself.
- `site`: the landing page.
- `host`: the server for remote machines.
- `src` and `src-tauri`: an older React app. The remote server, the file editor and some tests still read files from it, so it stays for now. Do not change it.

Crates and variables have `monocode` in their names. That is on purpose: see [NOTICE](NOTICE).

[docs/ROADMAP.md](docs/ROADMAP.md) shows what is planned. [AGENTS.md](AGENTS.md) has the working rules, for people and for coding agents.

## Before you open a pull request

```sh
npm run native:check
```

Keep it to one thing, and say what changed and why. Add a before and after picture for a change on screen.

Be kind: [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md). Security reports: [SECURITY.md](SECURITY.md).
