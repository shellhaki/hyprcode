# Provider setup

Install and sign in to at least one supported agent before using HyprCode. HyprCode runs the CLIs you install and reuses their existing logins.

Follow each provider’s linked installation guide for platform requirements and installation options. Use the installation and login commands below where provided.

- [Claude Code](https://claude.com/product/claude-code) - `claude auth login`
- [Codex](https://developers.openai.com/codex/cli) - `codex login`
- [Cursor CLI](https://cursor.com/cli) - `agent login`
- [Grok Build](https://docs.x.ai/build/overview) - `curl -fsSL https://x.ai/cli/install.sh | bash` then `grok login`
- [OpenCode](https://opencode.ai) - `opencode auth login`
- [Antigravity](https://antigravity.google/docs/cli-install) (macOS/Linux) - `curl -fsSL https://antigravity.google/cli/install.sh | bash`, then run `agy` once to sign in
- [Pi](https://pi.dev/) - `npm install -g @earendil-works/pi-coding-agent`
- [omp](https://omp.sh) - `curl -fsSL https://omp.sh/install | sh`
- [fx](https://fx.sh) - `curl -fsSL https://fx.sh/setup.sh | bash` then `fx login`
- [Hermes Agent](https://github.com/NousResearch/hermes-agent) - macOS/Linux: `curl -fsSL https://hermes-agent.nousresearch.com/install.sh | bash`; Windows PowerShell: `iex (irm https://hermes-agent.nousresearch.com/install.ps1)`; then run `hermes model`
- [Devin CLI](https://docs.devin.ai/cli) - macOS/Linux: `curl -fsSL https://cli.devin.ai/install.sh | bash` (or `brew install --cask devin-cli`); Windows PowerShell: `irm https://static.devin.ai/cli/setup.ps1 | iex`; then run `devin auth login` (HyprCode reuses that login)

One provider is enough. HyprCode probes for each CLI at startup and disables the ones it can’t find, with a hint about how to install them, so a missing Codex doesn’t stop you from working on anything else.

Once a provider is installed and signed in, open a project folder in HyprCode, choose that agent, and send a message. For sessions on another machine, install and authenticate the providers on the host as described in [remote access](remote-access.md).

To run HyprCode from a checkout, see the [README](../README.md).

## Changing access during a reply

Choose an access mode in the composer. HyprCode immediately uses it for new
permission decisions and toolbox calls in a local chat. Open questions still
need an answer. The choice also carries over to your next message.

The picker shows the last mode the agent confirmed. If it still says **Full
access**, use **Stop** to end the turn before the agent does more work.
A change cannot undo an action already underway.

| Agent | When the agent changes |
| --- | --- |
| Claude Code | During the reply if Claude accepts the permission mode. A process started in Read-only has a restricted tool list and needs the next message. |
| Antigravity, Hermes, fx, Devin | During the reply if the session advertises the matching ACP mode and accepts `session/set_mode`. Devin needs the next message for Supervised because it loads edit confirmation settings at launch. |
| Cursor, Grok | Next message. Cursor uses its own permission policy and Grok uses launch options for access. |
| Codex | Next message. Approval policy and sandbox are set at turn start. |
| OpenCode 2 | Immediately, for the chat and its running subagents. A turn that started in Read only keeps it until the next message. |
| OpenCode 1 | Next message. Session rules are set when creating or resuming the session. |
| Pi, omp | Next message. Tool selection happens at launch. Extensions still control their own confirmations. |

If the agent refuses or does not confirm within four seconds, the picker keeps
the old mode and shows the choice for the next message. Plan mode, Cots,
remote sessions, orchestrated workers and side questions keep their own rules.
