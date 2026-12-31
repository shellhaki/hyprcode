# HyprCode preview

HyprCode is the experimental Rust + GPUI app. The production app still
uses React/Tauri. Native builds have their own Cargo workspace and lockfile.

## Requirements

- Node.js 22+ and a current stable Rust toolchain.
- On macOS, Xcode with macOS components.
- Linux core checks need D-Bus headers and pkg-config (`libdbus-1-dev` and
  `pkg-config` on Debian/Ubuntu).
- At least one installed, signed-in agent CLI. See [provider setup](../providers.md).

The native commands do not require `npm install` or a frontend build.
macOS is the primary preview target. A Linux ARM64 source build has been
smoke-tested in a VM; Linux x64 packages and Windows GUI interaction still need
runtime testing. See [preview limitations](parity.md).

Fenced `mermaid` blocks render as native diagrams in Markdown previews and
conversations. See [Mermaid diagrams](mermaid.md) for examples and limitations.
For interactive visuals, use `/visualize` in an idle local desktop conversation
or ask a Cot directly. See [session visuals](visuals.md).

## Settings → Skills

**hstack** is on by default. Open the hstack chip beside the message box to
see the guides an agent has read in this chat. Turn it off there or in Skills.
The switch controls what HyprCode sends from the next message. An agent can
still remember earlier instructions or use skills you installed yourself.

The native build needs `vendor/hstack/skills` and `vendor/hstack/LICENSE`.
It includes the text files and scripts from v0.3.0 and omits the sample
`hstack-motion/kit/public/logo.png`. The first local chat uses an existing
installation for its agent or unpacks the guides in HyprCode’s data folder.

## Cots

A Cot's **Overview** tab brings together its current activity, a contribution
calendar, today's work, upcoming habits and new documents. **Sub-agents** lists
the sessions it launched, with their model, provider, checkout and state. Cots
are prompted to delegate longer tasks to background sessions, whose final
reports return to the Cot chat.

Contribution counts come from the Cot's sessions, including saved history:
commits and pull requests opened, merged or reviewed through supported agent
tools. Opened pull requests are checked for later merges through the GitHub CLI.
Records are stored in `hyprcode.db.gpui.sqlite3` alongside native preferences.

In the Cot's **Settings → General → Heartbeat** section, **Check in on its own**
controls inactivity checks. They are enabled by default with a 30-minute quiet
interval; choose 15 minutes, 30 minutes, 1 hour or 2 hours, or turn them off.
While the native app is running, an idle Cot with an existing conversation can
review sessions, notes and inbox changes in its assigned projects and suggest
up to two follow-ups. It can also perform recurring checks already described
in its soul's standing instructions. New work is proposed for the user to accept.

Heartbeats keep the Cot's selected permission mode and use its provider account,
with a smaller model when its catalog offers one. Quiet checks leave no report
or retained side session, and repeated quiet results extend the interval up to
four hours. Recent suggestions and the last check time are saved in the Cot's
`heartbeat.json` file to avoid repeating
the same follow-ups after a restart. Scheduled habits take priority over
heartbeats. Live scheduler and provider behavior still need broader testing;
see [verification](verification.md).

## Develop

From the repository root:

```sh
npm run native:dev
```

Development uses a separate database. To open a particular project:

```sh
npm run native:dev -- --cwd /path/to/project
```

Type `r` then Enter in the terminal to rebuild and restart. The current app stays
open until the new build succeeds. Ctrl+C stops the app and runner. There is no
hot reload or automatic rebuild on save.

On macOS, the command packages and launches `HyprCode.app`. Other
platforms launch the executable directly.

## Build

```sh
npm run native:build
```

This creates an optimized build without launching it. The release app uses
its own `HyprCode` data folder and never opens MonoCode's.

On macOS, open:

```sh
open "crates/monocode-gpui/target/release/HyprCode.app"
```

The app has a separate name and application ID (`com.hyprcode.app`) so it can be
installed alongside MonoCode. Local source builds are signed locally, without
Apple notarization or configured automatic updates. Linux and Windows builds
produce a standalone executable
under `crates/monocode-gpui/target/release/`. `CARGO_TARGET_DIR` and
`CARGO_BUILD_TARGET` can change these output paths.

The **Build** GitHub Actions workflow runs checks and build
verification.

## Data and configuration

Development and release builds each store `hyprcode.db` in their own folder:

| Platform | Release | Development |
| --- | --- | --- |
| macOS | `~/Library/Application Support/HyprCode/` | `~/Library/Application Support/HyprCode Development/` |
| Linux | `$XDG_DATA_HOME/HyprCode/`, or `~/.local/share/HyprCode/` | the same place, `HyprCode Development/` |
| Windows | `%LOCALAPPDATA%\HyprCode\` | `%LOCALAPPDATA%\HyprCode Development\` |

`MONOCODE_NATIVE_DATA_DIR` overrides the development folder. `--db PATH` opens
a specific database. Preferences are saved beside the database in
`hyprcode.db.gpui.sqlite3`, and sounds, pictures and checkpoints go in the same
folder. The macOS log is `~/Library/Logs/HyprCode/gpui.log`.

HyprCode never opens MonoCode's data or preferences. The store refuses any path
inside `com.monocode.*` or `Monocode Development`, also through a link. The
folder choice and this check are in `crates/monocode-core/src/app_data.rs`.

To inspect a release database without opening a window or changing it:

```sh
crates/monocode-gpui/target/release/monocode-gpui --check-data
```

On Windows, the terminal prefers PowerShell 7 (`pwsh.exe`), then Windows
PowerShell (`powershell.exe`), with `COMSPEC`/`cmd.exe` as the fallback. A `SHELL`
environment variable pointing to an installed native executable overrides this
order. Missing executables and Unix-only shell paths are ignored.

Provider CLI paths can be changed in Settings → Providers. CLI authentication
continues to use each provider's existing sign-in.

## Checks and fixtures

```sh
npm run native:check
```

This runs the script tests, Rust formatting, strict Clippy and native tests.
See [verification](verification.md) for individual commands, optional provider
checks and the latest recorded results.

A synthetic long-history fixture uses development data and makes no provider
request:

```sh
MONOCODE_NATIVE_DATA_DIR=/tmp/monocode-native-lab npm run native:dev -- --fixture
```

Fixtures are refused with production data. Use a fresh temporary directory when
you want an empty fixture store.

## Contributing

See [architecture](migration.md) for the crate boundaries and renderer patches,
and [preview limitations](parity.md) for remaining work. The
[session visuals guide](visuals.md) documents the agent-facing visual API and
examples.
