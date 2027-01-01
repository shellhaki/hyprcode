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

> [!NOTE]
> **This is an early version.** Things will still break, change and move without notice. Keep your work in Git.

## Install

**Mac with Apple Silicon, or Linux (x64):**

```sh
curl -fsSL https://raw.githubusercontent.com/shellhaki/hyprcode/main/install.sh | sh
```

It checks the download, uses no `sudo`, and puts HyprCode in Applications (on Linux, in `~/.local/bin`). The app then updates itself: it tells you about a new version and installs it when you say so. Versions before 0.1.4 need this command once more. Your chats and settings stay.

**Windows (x64):** download `HyprCode-Windows-x64.tar.gz` from the [latest release](https://github.com/shellhaki/hyprcode/releases/latest) and unpack it and open `HyprCode.exe`. Windows shows a blue warning the first time, because the app is not signed yet. Choose **More info**, then **Run anyway**.

We use and test the Mac version. The Windows version works on Windows 11. The Linux version is a beta that nobody has tried yet, so please [report what breaks](https://github.com/shellhaki/hyprcode/issues).

You also need at least one agent, such as Claude Code or Codex, [installed and signed in](docs/providers.md).

> On a Mac, use the command and not a download from the browser. HyprCode is not signed with an Apple certificate yet, and macOS blocks browser downloads without one.

HyprCode drives the agents you already have, with the subscriptions you already pay for. It is built in Rust and draws its own window with [GPUI](https://www.gpui.rs), so there is no browser inside.

## Lanes

Every agent gets a lane. The one you are in is wide. The others stay beside it as narrow strips that show what they do, and what they ask you.

## What works today

- **Many agents, one window.** Claude Code, Codex, Cursor, OpenCode, Pi, omp, Grok Build, fx, Hermes, Antigravity and Devin.
- **Live progress.** An agent's steps stay in sight above the message box, with a branch for each step that runs at the same time.
- **Answer from anywhere.** Allow or deny a command from the strip, without leaving the chat you are in.
- **Talk while it works.** Send a message to a working agent, or ask a side question with `/btw`.
- **Three themes.** Grey, black and white, with glass you can turn on or off.
- **Tools for every agent.** An agent can draw a chart or put a file in the chat. You choose Always, Ask or Never for each tool.
- **The rest of the desk.** Files, changes, a terminal, Git worktrees, notes, charts and scheduled tasks.

Not every agent can do all of this. How much works depends on the agent.

## What is next

- More tools that every agent can use: pull request help and control of Mac apps.
- A skills marketplace.
- Remote machines.

The full list is in the [roadmap](docs/ROADMAP.md).

## Build it yourself

For macOS, Linux and Windows.

### 1. Get ready

Install these first:

- [Git](https://git-scm.com), [Node.js](https://nodejs.org) 22 or newer, and [Rust](https://rustup.rs) (current stable).
- At least one agent, such as Claude Code or Codex, [installed and signed in](docs/providers.md).

Then what your system needs:

<details>
<summary><b>macOS</b></summary>

Install Xcode from the App Store and open it once, so it can add its macOS parts.

</details>

<details>
<summary><b>Linux</b> (untested)</summary>

On Ubuntu or Debian:

```sh
sudo apt-get install clang cmake ninja-build pkg-config libfontconfig1-dev libfreetype6-dev \
  libxcb1-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-randr0-dev libxkbcommon-dev \
  libxkbcommon-x11-dev libwayland-dev libasound2-dev libx11-xcb-dev libegl1-mesa-dev \
  libvulkan-dev libdbus-1-dev
```

</details>

<details>
<summary><b>Windows</b></summary>

Install [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with "Desktop development with C++".

</details>

### 2. Try it

```sh
git clone https://github.com/shellhaki/hyprcode.git
cd hyprcode
npm run native:dev
```

There is no `npm install` step. The first build takes a while. To use more of your processor, put `CARGO_BUILD_JOBS=8` before the command.

The app opens with its own development data, so nothing you do here touches an installed HyprCode. In the terminal, type `r` and press Enter to build again and restart. Press Ctrl+C to stop.

### 3. Install it

```sh
npm run native:build
```

**macOS:** copy the app to Applications, then open it.

```sh
cp -R crates/monocode-gpui/target/release/HyprCode.app /Applications/
open /Applications/HyprCode.app
```

**Linux and Windows:** run the program from `crates/monocode-gpui/target/release/`. It is called `monocode-gpui`, or `monocode-gpui.exe` on Windows.

To update, run `git pull`, build again and copy again.

### 4. Test it

```sh
npm run native:check
```

This checks the formatting and the code, and runs all tests. It takes about ten minutes, needs no agent and uses none of your plan. To run only the tests whose name has a word in it, such as `lanes`:

```sh
cargo test --locked --manifest-path crates/monocode-gpui/Cargo.toml --profile native-dev -p monocode-gpui lanes
```

The [native guide](docs/native/README.md) says where your data is kept, and more.

## License

[MIT](LICENSE). The open source work HyprCode builds on is credited in [NOTICE](NOTICE) and in the app under About. Names and logos of agents belong to their owners, and HyprCode is not affiliated with them.
