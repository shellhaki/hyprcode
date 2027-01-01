# HyprCode changelog

The app shows the section of its own version under "What's new".
MonoCode's history, up to the fork, is in [its repository](https://github.com/hardbeat920/monocode/blob/main/CHANGELOG.md).

## [0.1.4] - 2027-01-02

- HyprCode updates itself. It tells you about a new version in the sidebar, and installs it when you click. Your chats stay.
- It asks first when an agent is still working.
- It only installs updates signed by HyprCode.

## [0.1.3] - 2027-01-01

- A clearer font, Inter, on every system.
- Three themes, grey, black and white, and one switch that turns glass on or off.
  Other colors and the see-through slider are gone. HyprCode now starts in grey.
- Open any command to read all of it and its output, while it runs or after. Thanks to @MatrixTechTeam.
- Commands that run in the background say so, and the step counts them.
- Edit any message you sent, not only the last one, also in a Cot's chat. Sending the edit removes everything after that message. This works with Codex, OpenCode, Pi and omp; for other agents the button says why not.
- OpenCode 1 also undoes the file changes made after that message. OpenCode 2 leaves your files alone.
- Tap or click a message to show its buttons, so they work without a mouse.
- OpenCode 2 no longer asks a second time for HyprCode's own tools.
- Editing a message no longer fails because the last Codex process is still closing.

## [0.1.2] - 2027-01-01

- Change access while an agent works. OpenCode, Claude Code and agents that support it follow at once; for the others you see that it starts with the next message.
- Loading lights and the small runner move smoothly, at up to 60 frames a second. They slow down to save battery in Low Power Mode and behind other windows.
- Chat file links find files in subfolders, offer a choice for duplicate names and tell you when a file was moved or deleted.
- A command row always shows its command, also when it only waits or prints.
- Windows is out of beta.

## [0.1.1] - 2026-12-31

- A browser your agent can use, on a Mac. It opens the page it is building beside the chat, reads it, clicks, types and takes pictures. You watch, take over or close it.
- The browser asks before it opens a new site. On sites outside your Mac it can only look and follow links.
- The "Open Browser" link in Explorer is gone. The browser opens when an agent needs it.
- hstack is built in: guides that teach every agent to plan, check and test. It is on by default. See which guides an agent read in the chat, and turn it off in Settings → Skills.

## [0.1.0] - 2026-12-31

The first version of HyprCode.

- Lanes: every agent gets a lane, and answers you beside the one you are in.
- A first screen with a lane for each agent on your computer.
- Live steps above the message box, also for work that runs at the same time.
- `/btw` for a side question while an agent works.
- Tools for every agent, with Always, Ask or Never for each.
- Glass themes, or any colour you pick.
- Check results beside a pull request, with a link to each check.
- PDFs beside the chat, on a Mac.
- The Git branch of the open folder at the bottom of the window.
- OpenCode asks in plain words, and can be allowed for the whole session.
- Command D opens and closes Changes. Splitting a pane is now Command \.
