# HyprCode design

Status: **approved by the owner on 2026-12-29.** Ask before changing it.
`site/proposal/index.html` is the approved board for the logo and app themes. The page itself is in `site/public/`.

## Logo

Hare: the H from HyprCode as a small, quick animal, with one ear shorter than the other.

- `site/logo/hare.svg` at 25 px and above; `site/logo/hare-small.svg` at 24 px and below.
- One solid colour: the theme's text colour. The eyes are holes and show the background.
- Do not mirror it, tilt it, outline it or add effects. Do not colour it orange, or give it side arms or a mouth: it must not look like another coding tool's mascot.
- Motion: the eyes may blink or look around while an agent works. Nothing else moves.
- Wordmark: the hare replaces the H, followed by "yprCode" in the system font at weight 700. The hare stands on the baseline and its short ear is as tall as a capital. Turn the letters into paths before using it outside the site.
- App icon: the white hare on a black tile. In the app's own rows the hare takes the text colour.
- In plain text, and for screen readers, the name is always "HyprCode".

## Themes

Each theme is tinted glass over a blurred desktop. "Tint" is how much of the glass colour covers it.

| Theme | Glass | Tint | Text | Quiet text | Buttons |
| --- | --- | --- | --- | --- | --- |
| Clear Blue | `#d3e9fc` | 72% | `#0b2036` | `#203e58` | `#0b66d8` |
| Black (default) | `#090b0e` | 80% | `#f1f4f8` | `#c5ccd5` | `#6cb2ff` |
| Grey | `#282b30` | 80% | `#f2f3f5` | `#d0d3d8` | `#b9c2ce` |
| Red | `#3a0f16` | 80% | `#fff0f1` | `#eccace` | `#ff8d95` |
| Purple | `#25163f` | 80% | `#f6f1ff` | `#d8cbee` | `#bd9bff` |
| White | `#ffffff` | 76% | `#14181d` | `#3a424c` | `#14181d` |

**Your colour:** one colour picker makes a full theme. The user can also change how
see-through any theme is. Quiet text must keep at least 4.5:1 contrast over both a
pure black and a pure white desktop. If it would not, adjust lightness, then raise
the tint. The working formula is `custom()` in `site/proposal/index.html`.

Where a system cannot blur the desktop, or the user asks for less transparency, use the glass colour as solid.

## Site

On 2026-12-29 the owner rejected the blue page and asked for the look of
[usemono.dev](https://www.usemono.dev/), MonoCode's site. The blue themes above are for
the app only; there, Black is the default since the same day. We follow that site's style, not its files: our logo, words, code and drawing are our own.

The first screen: the wordmark, one line, and the way to install that fits the visitor's system (the command with a Copy
button on Mac and Linux, a download button on Windows, marked beta). The background is one solid colour. Top right: the
GitHub mark with the star count, then the light and dark button.

Below it: one large picture, later the owner's video; the features as one list of steps, drawn like the steps in the
app, which tick off as you scroll; and Install, with one panel for the selected system. Real
pictures of the app only, no cards, no Pause button.

Each screen size has its own picture:

- **Wide (over 1024 px):** a faint drawing of the app fills the background. A soft light drifts over it and follows the pointer.
- **Tablet (601 to 1024 px):** the same drawing is a solid window at the bottom, with the hare looking over it.
- **Phone (up to 600 px):** no window. One big hare looks up from the bottom edge.
- **Phone on its side:** no picture.

The hares' eyes look around, and follow a pointer or finger.

| Use | Dark | Light |
| --- | --- | --- |
| Page | `#000000` | `#ffffff` |
| Text, main button | `#ffffff` | `#0a0a0a` |
| Quiet text | `#a3a3a3` | `#5a5a5a` |
| Field border | `#707070` | `#8a8a8a` |
| Error | `#ff9aa2` | `#b3202c` |

- The page follows the system's light or dark setting. A button switches it, and the choice is saved.
- No accent colour. Install controls have softly rounded corners.
- Type is the system font. The wordmark is weight 700, 54 to 92 px; other text is 400 and 500. No font files.
- Agent logos are in `site/public/logos/`, copied from the app, cropped, and shown in one colour. Each has its name as alt text. They belong to their owners and only show what HyprCode works with.
- The logo row pauses under the pointer. Nothing moves when the system asks for less motion.

### Install

The first screen and Install use the same dark terminal in both themes. Keep
`curl -fsSL https://hyprcode.apienvi.workers.dev/install | sh` on one line.
On narrow screens the command scrolls behind a soft fade. The unselectable
`$` prompt and Copy button stay in place. Copy takes only the command,
announces “Copied” and shows a tick for two seconds. The short URL uses
the 302 redirect in `site/public/_redirects`.

Centre the three system tabs under “Install it.” Start on the detected system.
Left and right arrows switch tabs. Home and End jump to the first and last.
Without JavaScript, stack the instructions with system headings and leave
the commands selectable. Linux also offers a secondary archive download.
Windows uses a download button in both places, with three numbered steps
and a signing warning in Install.

Put compatibility details below each action. Mark Linux and Windows as Beta
and explain it once beside the release notes. Keep touch targets at least
44 px high and keyboard focus visible in both themes.

## Page copy

The words are in `site/public/index.html`. The page in `site/proposal/index.html` is an old idea and is no longer used.
