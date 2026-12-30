<p align="center">
  <img src="site/public/favicon.svg" width="72" alt="">
</p>

<h1 align="center">HyprCode</h1>

<p align="center">
  <strong>A native desktop home for your coding agents.</strong><br>
  See them all work side by side, and step in when one needs you.
</p>

<p align="center">
  <img src="docs/images/hyprcode.png" width="1000" alt="HyprCode with one chat open, a second chat waiting in a narrow lane beside it, and the list of chats on the left">
</p>

> [!WARNING]
> **HyprCode is still a work in progress.** There is no release yet. Things break, change and move without notice, and only macOS on Apple Silicon is tried regularly. Do not rely on it for important work.

HyprCode drives the agents you already have, with the subscriptions you already pay for. It is built in Rust and draws its own window with [GPUI](https://www.gpui.rs), so there is no browser inside.

## Lanes

Every agent gets a lane. The one you are in is wide. The others stay beside it as narrow strips that show what they do, and what they ask you.

<p align="center">
  <img src="docs/images/lanes.webp" width="1000" alt="Recording: lanes grow and shrink as different chats are opened, and a waiting command is allowed from its strip">
</p>

<p align="center"><sub>Recorded from the app with demo chats.</sub></p>

## What works today

- **Many agents, one window.** Claude Code, Codex, Cursor, OpenCode, Pi, omp, Grok Build, fx, Hermes, Antigravity and Devin.
- **Live progress.** An agent's steps stay in sight above the message box, with a branch for each step that runs at the same time.
- **Answer from anywhere.** Allow or deny a command from the strip, without leaving the chat you are in.
- **Talk while it works.** Send a message to a working agent, or ask a side question with `/btw`.
- **Glass themes.** Black, Clear Blue, Grey, Red, Purple, White, or any colour you pick.
- **The rest of the desk.** Files, changes, a terminal, Git worktrees, notes, charts and scheduled tasks.

Not every agent can do all of this. How much works depends on the agent.

## What is next

- One set of tools that every agent can use, with a permission for each tool. Being built now.
- A browser beside the chat, so an agent can look at the site it builds.
- Remote machines, one install command, and updates inside the app.

The full list is in the [roadmap](docs/ROADMAP.md). To hear when the first version is out, leave your email on the [website](https://hyprcode.apienvi.workers.dev).

## Try it

You need macOS on Apple Silicon, Xcode, Node.js 22+, a current stable Rust toolchain, and at least one agent that is [installed and signed in](docs/providers.md). The first build takes a while.

```sh
git clone https://github.com/shellhaki/hyprcode.git
cd hyprcode
npm run native:dev
```

This opens the app with its own development data. The [native guide](docs/native/README.md) explains the rest.

## License

[MIT](LICENSE). The open source work HyprCode builds on is credited in [NOTICE](NOTICE) and in the app under About. Names and logos of agents belong to their owners, and HyprCode is not affiliated with them.
