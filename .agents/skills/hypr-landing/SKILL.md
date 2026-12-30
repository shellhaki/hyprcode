---
name: hypr-landing
description: Build, change or check the HyprCode landing page in site/. Use for page copy, layout, the email form and publishing.
---

# Landing page

Static HTML, CSS and a little JavaScript in `site/public/`. `site/worker.js` saves the email form, and `site/mail.js` sends the hello email. No framework, unless the owner asks.
Read `site/DESIGN.md` first. If it does not exist, that is task 1.1: propose it and wait for approval.

## Say only what is true

Mention only features that work today, using `docs/ROADMAP.md`.

- "MIT at launch", not "open source", until the code is public.
- No MonoCode line on the page: the owner removed it. The credit stays in `LICENSE`, `NOTICE` and the app's About screen (task 2.5).
- "Works with your installed Claude Code and Codex". Never suggest that Anthropic or OpenAI made or endorsed this, and do not use their logos in ours.
- No invented users, quotes, numbers or benchmarks. Use real screenshots of our app. The faint background drawing is decoration, so never describe it as a screenshot.

## Page order

1. The wordmark (the hare is its H), one line and the email box
2. A moving row of agent logos, each with its name as alt text
3. The picture for that screen size, described in `site/DESIGN.md`

The owner wants nothing below this. Do not add sections.

Write short, plain sentences. Cut words like "seamless", "supercharge" and "revolutionary".
Avoid the default look: purple gradients, a grid of identical cards, an icon above every heading.

## Email form

Collect only the address. Check it on the server, limit repeated requests, and give
the same reply for new and existing addresses. Say what the address is used for.

In `site/`: `npm ci` once, `npm run dev` for the page and form on port 8793, `npm test` after any
change to `worker.js`, `mail.js` or `migrations/`. Local runs send no real email. The local list is in `site/.wrangler/` and never leaves this computer.

## Check

- widths 375, 768 and 1440: no sideways scroll, no cut text
- Tab reaches every control with a visible focus ring
- text contrast is at least 4.5:1
- `prefers-reduced-motion` stops movement
- the page reads well with JavaScript off
- title, description, social image and favicon are set
- no errors in the browser console

Publishing needs the owner's yes, every time. Then: `npx wrangler d1 migrations apply hyprcode-waitlist --remote` if there is a new migration, and `npx wrangler deploy`.
Never replace the `LINK_KEY` secret: it breaks the "leave the list" links already sent.
