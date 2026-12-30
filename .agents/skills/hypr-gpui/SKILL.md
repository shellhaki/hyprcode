---
name: hypr-gpui
description: Build or change HyprCode desktop screens in Rust and GPUI. Use for buttons, settings pages, panes, layout, colours, clicks and UI tests.
---

# Change a screen

## Steps

1. Find the most similar thing already on screen and open its code. Copy its structure.
2. Put logic in `monocode-core` (skill `hypr-core`). The view only shows state and sends actions.
3. Store state as a field on the view struct. Change it in a listener, then call `cx.notify()`.
4. Compile. Add a test. Then look at it in the app.

## Shapes to copy

Click handler, from `settings/pages/mcp.rs`:

```rust
.on_click(cx.listener(|this, _, _, cx| {
    this.mcp_show_all = !this.mcp_show_all;
    cx.notify();
}))
```

- Buttons: `primary_button`, `secondary_button` in `settings/widgets.rs`. Icon buttons: `icon_button` in `theme.rs`.
- Colours: `content(alpha)` for text, `accent_color()`, `pane_fill()`, `floating_fill()` in `theme.rs`. No raw hex in views; it breaks light mode.
- Status colours: `signal(0xHEX)` moves the colour until it reads on the theme's glass. Text on the accent: `on_accent()`. Switches: `switch_colors(on)`. Text needs `content(0.3)` or more; `0.2` and below is for fills and borders.
- Backgrounds: `inset_pane_fill()` (or `classic_pane_fill()`) behind chat, `code_fill()` behind code, changes and the terminal. The sidebar and top bar add no fill of their own. Menus, tooltips and cards over other content: `floating_fill()`. Ask `is_light()`, never the saved theme setting: a project can show a dark theme in a light app.
- Blur: paint a blurred card only when `solid_cards()` is false, and give it a solid `floating_fill()` otherwise. It is true in light themes and when the system asks for less transparency (`transparency::reduced()`).
- Themes live in `settings/glass_themes.rs`: six built in, plus `custom(color)` for "Your color". `configure_project` in `theme.rs` turns the chosen one into every colour on screen. To change a colour everywhere, change it there, not in a view.
- Contrast, over a black and a white desktop: text 4.5:1 (`READABLE`), accent on buttons 3:1 (`VISIBLE`). A new theme or token must pass the tests in `theme.rs` and `glass_themes.rs`.
- Show a theme to pick with `theme_tile()` in `settings/theme_tiles.rs`.
- Clickable elements need a unique, stable `.id(...)`. In a list, build it from the item's own id, not its position.

## Add a settings page

`Section` in `settings/model.rs` lists the pages. Add the variant, then update:

1. `GROUPS` and `ALL`, including the array length in its type
2. every `match` the compiler reports
3. the page in `settings/pages/`, and its line in `settings/pages/mod.rs`

## Never block the screen

No file, network, database, Git or process work inside `render` or a click handler.
Run it on the background executor and update the view when it returns. Find a
current example with `rg -n "background_executor\(\)|background_spawn" crates/monocode-gpui/src` and copy it.
Keep the returned `Task` in a field, or call `.detach()`. A dropped task is cancelled.

## Every screen needs

loading, empty, error (what happened and what to do), long text, narrow window,
light and dark, keyboard use, and a disabled state while work is running.

## Test

Copy a test from `settings/layout_tests.rs`. It opens a window in memory and checks
elements with `debug_bounds("name")`; the element needs a matching `debug_selector`.
Test what the user sees change, not private details.

## If it does not compile

- "cannot borrow `cx`": finish using one borrow, or clone the small value, before the next.
- "does not live long enough" in a closure: clone the value before the closure and use `move`.
- "method not found" on `div()`: check `use gpui::{prelude::*, ...}`. `.on_click` also needs `.id(...)` first.
