use gpui::{AnyElement, Div, Hsla, Role, Stateful, Svg, div, img, prelude::*, px, rgb, rgba, svg};
// Shared appearance tokens. Interaction fills use translucent content ink
// rather than opaque replacement greys.
pub(crate) const CHAT: u32 = 0x141414;
pub(crate) const TEXT: u32 = 0xebebeb;
/// The contrast text must keep with what is behind it.
pub(crate) const READABLE: f32 = 4.5;
/// The contrast a button or switch needs to stand out from the glass.
const VISIBLE: f32 = 3.;
pub(crate) const ACCENT: u32 = 0x4da3f5;
pub(crate) const COLUMN: f32 = 832.;
/// The transcript's side padding inside `COLUMN`: the docked composer's
/// 10px inset, 1px border and 12px text padding, so prose lines up with the
/// composer's text as it scrolls past.
pub(crate) const COLUMN_PAD: f32 = 23.;
pub(crate) const TITLE_BAR_HEIGHT: f32 = 40.;
pub(crate) const TITLE_TAB_TEXT_SIZE: f32 = 13.;
pub(crate) const TITLE_TAB_MAX_WIDTH: f32 = 224.;
pub(crate) const PANE_HEADER_HEIGHT: f32 = 36.;
/// Every tab's plate: title, file and terminal tabs, and the new-tab button.
pub(crate) const TAB_PLATE_HEIGHT: f32 = 27.;

/// Attachment previews keep a fixed crop, independent of image dimensions.
pub(crate) fn attachment_thumbnail(source: impl Into<gpui::ImageSource>) -> gpui::AnyElement {
    div()
        .size(px(36.))
        .min_w(px(36.))
        .min_h(px(36.))
        .max_w(px(36.))
        .max_h(px(36.))
        .flex_shrink_0()
        .rounded_lg()
        .overflow_hidden()
        .child(
            img(source)
                .size(px(36.))
                .aspect_square()
                .flex_shrink_0()
                .rounded_lg()
                .object_fit(gpui::ObjectFit::Cover),
        )
        .into_any_element()
}

#[derive(Clone, Copy, PartialEq)]
struct Tokens {
    light: bool,
    /// Whether the desktop shows through the window.
    glass: bool,
    /// Whether menus and cards are solid instead of blurring what is behind.
    solid_cards: bool,
    ink: Hsla,
    /// The faintest strength at which `ink` still reads as text.
    weakest_text: f32,
    /// A card over the desktop that makes text hardest to read.
    hardest_surface: Hsla,
    /// The fill of main buttons.
    button: Hsla,
    accent: Hsla,
    user_accent: Option<Hsla>,
    shell: Hsla,
    pane: Hsla,
    /// Behind reading areas such as chat.
    inset_pane: Hsla,
    syntax: [u32; 11],
    /// The terminal's 16 colors when used for text.
    terminal: [u32; 16],
    diff: [u32; 4],
    diff_strong: bool,
}
thread_local! {
    /// What views paint with: the target, or a step of the tween toward it.
    static TOKENS: std::cell::RefCell<Option<Tokens>> = const { std::cell::RefCell::new(None) };
    static TARGET: std::cell::RefCell<Option<Tokens>> = const { std::cell::RefCell::new(None) };
    static TWEEN: std::cell::Cell<Option<(Tokens, std::time::Instant)>> = const { std::cell::Cell::new(None) };
}
/// How much of the desktop shows behind chat, in percent. The owner approved
/// this in docs/plans/2.7-glass-and-themes.md.
const READING_CLEAR: f32 = 6.;
/// Switching to a project with other colors blends into them over this long.
const TWEEN_LENGTH: std::time::Duration = std::time::Duration::from_millis(360);

#[cfg(test)]
pub(crate) fn configure(p: &crate::settings::Preferences, system_light: bool) -> bool {
    configure_project(p, None, system_light, false)
}
/// Paint with `project`'s colors in place of the app-wide ones. With
/// `animate`, a change of colors blends from what is on screen; call again
/// each frame while [`tweening`] so the blend advances. Returns whether the
/// painted colors changed.
pub(crate) fn configure_project(
    p: &crate::settings::Preferences,
    project: Option<&monocode_core::project_appearance::ProjectTheme>,
    system_light: bool,
    animate: bool,
) -> bool {
    let light = p.theme == "light" || (p.theme == "system" && system_light);
    let mut theme = p.glass_theme(project.and_then(|t| t.glass.as_deref()), light);
    let reduced = crate::transparency::reduced();
    if !GLASS_PLATFORM || reduced {
        theme.tint = 1.;
    }
    // The theme decides: a project can show a light one in dark mode.
    let light = theme.light;
    let glass = theme.tint < 1.;
    let mut shell: Hsla = rgb(theme.glass).into();
    shell.a = theme.tint;
    let mut pane = shell;
    pane.a = if glass { 0.28 } else { 1. };
    // The window already paints its glass tint, so reading areas only add what
    // is missing. Solid content keeps its deeper dark or white tone.
    let mut inset_pane = shell;
    if glass {
        inset_pane.a = theme.coat(READING_CLEAR);
    } else {
        inset_pane.l = if light { 1. } else { shell.l * 0.45 };
        inset_pane.a = 1.;
    }
    let ink: Hsla = rgb(theme.text).into();
    let hardest_surface = theme.hardest_surface();
    // A picked accent may match the glass, such as white in a light theme.
    let accent = |color: u32, ratio: f32| {
        visible_accent(rgb(color).into(), ink, hardest_surface, ratio, light)
    };
    let picked = match project {
        Some(t) => t.accent_color.as_deref(),
        None => p.accent_color.as_deref(),
    }
    .filter(|s| s.len() == 7)
    .and_then(|s| u32::from_str_radix(s.trim_start_matches('#'), 16).ok());
    let button = picked.map(|color| accent(color, VISIBLE));
    let read_on = |color: u32, surfaces: &[Hsla]| {
        let color = surfaces.iter().fold(rgb(color).into(), |color, surface| {
            readable(color, *surface, READABLE, light)
        });
        crate::settings::hex(color.to_rgb())
    };
    let solid = rgb(theme.glass);
    let mut diff = diff_palette(&p.diff_palette, light);
    let diff_strong = p.diff_palette == "high-contrast";
    // Added and removed lines, then the darker strip beside them.
    let lines = [diff[0], diff[1]]
        .map(|color| crate::settings::mix(solid, rgb(color), diff_wash(false, diff_strong)));
    let strips = [0, 1]
        .map(|i| crate::settings::mix(lines[i], rgb(diff[i]), diff_wash(true, diff_strong)).into());
    for color in &mut diff[2..] {
        *color = read_on(*color, &[hardest_surface, strips[0], strips[1]]);
    }
    // Code is on a solid surface in files and changes, and on a card in chat.
    let chat = theme.see_through(READING_CLEAR as u32).hardest_surface();
    let syntax = syntax_palette(light)
        .map(|color| read_on(color, &[chat, lines[0].into(), lines[1].into()]));
    // Black and white stay: programs also use them as backgrounds.
    let mut terminal = crate::terminal::ansi_palette(light);
    for (index, color) in terminal.iter_mut().enumerate() {
        if !matches!(index, 0 | 7 | 15) {
            *color = read_on(*color, &[solid.into()]);
        }
    }
    let tokens = Tokens {
        light,
        glass,
        solid_cards: light || reduced,
        ink,
        weakest_text: theme.weakest_text().unwrap_or(1.),
        hardest_surface,
        // Links and small text need more contrast than a filled button.
        accent: accent(picked.unwrap_or(theme.button), READABLE),
        user_accent: button,
        button: button.unwrap_or_else(|| rgb(theme.button).into()),
        shell,
        pane,
        inset_pane,
        diff,
        diff_strong,
        syntax,
        terminal,
    };
    let now = std::time::Instant::now();
    if TARGET.with(|t| t.replace(Some(tokens))) != Some(tokens) {
        let shown = TOKENS.with(|t| *t.borrow());
        // A light/dark flip repaints too much at once to blend well.
        TWEEN.set(
            shown
                .filter(|shown| animate && shown.light == light)
                .map(|shown| (shown, now)),
        );
    }
    let painted = match TWEEN.get() {
        Some((from, start)) => {
            let t = (now - start).as_secs_f32() / TWEEN_LENGTH.as_secs_f32();
            if t >= 1. {
                TWEEN.set(None);
                tokens
            } else {
                // Ease out: quick to respond, gentle to settle.
                from.mix(&tokens, 1. - (1. - t).powi(3))
            }
        }
        None => tokens,
    };
    TOKENS.with(|current| current.replace(Some(painted)) != Some(painted))
}
/// Whether colors are still blending toward a project's theme.
pub(crate) fn tweening() -> bool {
    TWEEN.get().is_some()
}
impl Tokens {
    fn mix(&self, to: &Self, t: f32) -> Self {
        let color = |a: Hsla, b: Hsla| -> Hsla {
            let (a, b) = (a.to_rgb(), b.to_rgb());
            gpui::Rgba {
                r: a.r + (b.r - a.r) * t,
                g: a.g + (b.g - a.g) * t,
                b: a.b + (b.b - a.b) * t,
                a: a.a + (b.a - a.a) * t,
            }
            .into()
        };
        let hex = |a: u32, b: u32| -> u32 {
            [16, 8, 0].iter().fold(0, |out, shift| {
                let (a, b) = (((a >> shift) & 0xff) as f32, ((b >> shift) & 0xff) as f32);
                out | (((a + (b - a) * t).round() as u32) << shift)
            })
        };
        Self {
            ink: color(self.ink, to.ink),
            weakest_text: self.weakest_text + (to.weakest_text - self.weakest_text) * t,
            hardest_surface: color(self.hardest_surface, to.hardest_surface),
            button: color(self.button, to.button),
            accent: color(self.accent, to.accent),
            // Going to or from the theme's own accent blends through it.
            user_accent: match (self.user_accent, to.user_accent) {
                (None, None) => None,
                (from, to_accent) => Some(color(
                    from.unwrap_or(self.accent),
                    to_accent.unwrap_or(to.accent),
                )),
            },
            shell: color(self.shell, to.shell),
            pane: color(self.pane, to.pane),
            inset_pane: color(self.inset_pane, to.inset_pane),
            syntax: std::array::from_fn(|i| hex(self.syntax[i], to.syntax[i])),
            terminal: std::array::from_fn(|i| hex(self.terminal[i], to.terminal[i])),
            diff: std::array::from_fn(|i| hex(self.diff[i], to.diff[i])),
            ..*to
        }
    }
}

/// Platforms whose compositor blurs the desktop behind the window: macOS
/// vibrancy and Windows Acrylic. Linux blur is compositor-dependent, so it
/// stays opaque rather than exposing the raw desktop.
pub(crate) const GLASS_PLATFORM: bool = cfg!(any(target_os = "macos", target_os = "windows"));
/// Whether the painted theme lets the desktop through.
pub(crate) fn window_glass() -> bool {
    TOKENS.with(|t| t.borrow().as_ref().is_some_and(|t| t.glass))
}
/// Whether menus and cards are solid: in light themes, and when the system
/// asks for less transparency.
pub(crate) fn solid_cards() -> bool {
    TOKENS.with(|t| t.borrow().as_ref().is_some_and(|t| t.solid_cards))
}
/// What the compositor puts behind a window that does or doesn't paint glass.
pub(crate) fn window_backdrop(glass: bool) -> gpui::WindowBackgroundAppearance {
    if glass && GLASS_PLATFORM {
        gpui::WindowBackgroundAppearance::Blurred
    } else {
        gpui::WindowBackgroundAppearance::Opaque
    }
}
pub(crate) fn accent_color() -> Hsla {
    TOKENS.with(|t| {
        t.borrow()
            .as_ref()
            .map(|t| t.accent)
            .unwrap_or_else(|| rgb(ACCENT).into())
    })
}
pub(crate) fn content(alpha: f32) -> Hsla {
    let (mut color, weakest) = TOKENS.with(|t| {
        t.borrow()
            .as_ref()
            .map(|t| (t.ink, t.weakest_text))
            .unwrap_or_else(|| (rgb(TEXT).into(), 0.3))
    });
    color.a = text_strength(alpha, weakest);
    color
}
/// Views ask for text at 0.3 and up, and for fills and borders at 0.2 and
/// below. Text strengths are squeezed into `weakest..=1`, so the quietest text
/// still reads on the theme's glass; fills and borders stay as they are.
fn text_strength(alpha: f32, weakest: f32) -> f32 {
    if alpha <= 0.2 {
        alpha
    } else if alpha < 0.3 {
        0.2 + (alpha - 0.2) * (weakest - 0.2) / (0.3 - 0.2)
    } else {
        // Lifts the middle strengths, which looked dim on dark glass.
        weakest + ((alpha - 0.3) / (1. - 0.3)).min(1.).powf(0.6) * (1. - weakest)
    }
}
/// WCAG relative luminance, ignoring alpha.
fn luminance(color: Hsla) -> f32 {
    let linear = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let c = color.to_rgb();
    0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
}
pub(crate) fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
    a.max(b) / a.min(b)
}
/// `color`, darkened (light themes) or lightened (dark themes) only as far as
/// it needs to reach `ratio` on `surface`. The hue stays.
fn readable(mut color: Hsla, surface: Hsla, ratio: f32, light: bool) -> Hsla {
    let step = if light { -0.01 } else { 0.01 };
    while contrast(color, surface) < ratio && (0. ..=1.).contains(&(color.l + step)) {
        color.l += step;
    }
    color
}
/// A code block colour. They come from a dark theme, so light themes darken
/// each one until it reads on the block's grey.
pub(crate) fn code_color(color: u32) -> Hsla {
    if !is_light() {
        return rgb(color).into();
    }
    thread_local! {
        static DARKENED: std::cell::RefCell<std::collections::HashMap<u32, Hsla>> =
            Default::default();
    }
    DARKENED.with(|known| {
        *known
            .borrow_mut()
            .entry(color)
            .or_insert_with(|| readable(rgb(color).into(), rgb(0xd6d6d6).into(), 4.5, true))
    })
}
fn visible_accent(color: Hsla, ink: Hsla, surface: Hsla, ratio: f32, light: bool) -> Hsla {
    if contrast(color, surface) < ratio && color.s < 0.1 {
        // White, black and greys have no hue to keep: use the theme's ink.
        ink
    } else {
        readable(color, surface, ratio, light)
    }
}
/// A status color such as red for errors, moved until it reads on the glass.
pub(crate) fn signal(color: u32) -> Hsla {
    let color: Hsla = rgb(color).into();
    TOKENS.with(|t| {
        t.borrow().as_ref().map_or(color, |t| {
            readable(color, t.hardest_surface, READABLE, t.light)
        })
    })
}
/// White or black, whichever reads better on `fill`.
fn ink_on(fill: Hsla) -> Hsla {
    if luminance(fill) > 0.179 {
        black(1.)
    } else {
        white(1.)
    }
}
/// Text and icons on the accent.
pub(crate) fn on_accent() -> Hsla {
    ink_on(accent_color())
}
/// A switch's track and knob.
pub(crate) fn switch_colors(on: bool) -> (Hsla, Hsla) {
    if on {
        let track = accent_color();
        // The knob stays white unless the track is nearly white itself.
        let knob = if luminance(track) > 0.6 {
            black(1.)
        } else {
            white(1.)
        };
        (track, knob)
    } else {
        (content(if is_light() { 0.25 } else { 0.2 }), white(1.))
    }
}

/// `[data-composer-box]::before` uses content ink at 3% over its backdrop.
/// Solid cards instead give the box the `background-base` surface.
pub(crate) fn composer_fill() -> Hsla {
    if solid_cards() {
        background_base()
    } else {
        content(0.03)
    }
}

/// The inset composer's frost; a solid surface has no backdrop blur.
pub(crate) fn composer_blur() -> f32 {
    if solid_cards() { 0. } else { 24. }
}

/// The accent picked in Settings; `None` keeps the theme's neutral ink.
fn user_accent() -> Option<Hsla> {
    TOKENS.with(|t| t.borrow().as_ref().and_then(|t| t.user_accent))
}
/// `var(--user-accent-color, var(--color-accent))`.
pub(crate) fn picked_accent() -> Hsla {
    user_accent().unwrap_or_else(accent_color)
}
/// `.user-message-bubble`: a picked accent tints sent messages at 24%.
pub(crate) fn user_bubble_fill() -> Hsla {
    user_accent().map_or(content(0.1), |a| a.opacity(0.24))
}
/// `.user-message-bubble[data-draft]`: an 8% wash inside a 38% dashed edge.
pub(crate) fn draft_bubble_fill() -> Hsla {
    user_accent().map_or(content(0.04), |a| a.opacity(0.08))
}
pub(crate) fn draft_bubble_edge() -> Hsla {
    user_accent().map_or(content(0.3), |a| a.opacity(0.38))
}
/// The send button's fill and ink: the picked accent, or the theme's button
/// color.
pub(crate) fn primary_action(enabled: bool) -> (Hsla, Hsla) {
    let button = TOKENS
        .with(|t| t.borrow().as_ref().map(|t| t.button))
        .unwrap_or_else(accent_color);
    if enabled {
        (button, ink_on(button))
    } else {
        (button.opacity(0.28), content(0.35))
    }
}

/// Selected text is tinted with the accent; light surfaces get a paler wash
/// so dark ink stays readable on top.
pub(crate) fn text_selection() -> Hsla {
    accent_color().opacity(if is_light() { 0.2 } else { 0.35 })
}

/// Light mode lifts the solid composer off the matching page with a soft
/// two-layer drop; dark mode's frosted box needs no shadow.
pub(crate) fn composer_shadow() -> Vec<gpui::BoxShadow> {
    if !is_light() {
        return Vec::new();
    }
    vec![
        gpui::BoxShadow::new(px(0.), px(1.), black(0.04)).blur_radius(px(2.)),
        gpui::BoxShadow::new(px(0.), px(6.), black(0.07))
            .blur_radius(px(20.))
            .spread_radius(px(-4.)),
    ]
}

/// Light themes paint floating surfaces opaque instead of frosting them.
pub(crate) fn is_light() -> bool {
    TOKENS.with(|tokens| tokens.borrow().as_ref().is_some_and(|t| t.light))
}
/// The opaque card behind popovers and modals in light themes, and wherever
/// the renderer has no backdrop blur.
pub(crate) fn floating_fill() -> Hsla {
    let mut fill = if is_light() {
        inset_pane_fill()
    } else {
        pane_fill()
    };
    if is_light() {
        fill.l = fill.l.max(0.995);
    }
    fill.a = 1.;
    fill
}

pub(crate) fn composer_border(focused: bool) -> Hsla {
    content(if focused { 0.2 } else { 0.1 })
}

pub(crate) fn title_tab_fill(selected: bool, hovered: bool) -> Hsla {
    content(if selected {
        0.1
    } else if hovered {
        0.07
    } else {
        0.04
    })
}

/// The plate for session tabs in the title bar.
/// Headline ink owns inactive dimming; the plate never fades its children.
/// Its icon tile sits as far from the left edge as from the top and bottom.
pub(crate) fn title_tab_plate(selected: bool, hovered: bool) -> Div {
    div()
        .h(px(TAB_PLATE_HEIGHT))
        .rounded_md()
        .pl(px(crate::tab_tile::tab_tile_inset()))
        .pr_2()
        .flex()
        .items_center()
        .bg(title_tab_fill(selected, hovered))
}
pub(crate) fn shell_fill() -> Hsla {
    if let Some(fill) = TOKENS.with(|t| t.borrow().as_ref().map(|t| t.shell)) {
        return fill;
    }
    if GLASS_PLATFORM {
        // #0d0d0d at 80%, with the stylesheet's #ebebeb 5% wash above it.
        rgba(0x1b1b1bcf).into()
    } else {
        rgb(0x181818).into()
    }
}
pub(crate) fn pane_fill() -> Hsla {
    if let Some(fill) = TOKENS.with(|t| t.borrow().as_ref().map(|t| t.pane)) {
        return fill;
    }
    if GLASS_PLATFORM {
        rgba(0x06060666).into()
    } else {
        rgb(CHAT).into()
    }
}
/// `--color-background-base`: the theme's opaque surface, also the ink on
/// solid `bg-content` buttons.
pub(crate) fn background_base() -> Hsla {
    let mut base = shell_fill();
    base.a = 1.;
    base
}
/// `--zen-rail`: ink 14% over the opaque base, the tree rails under tool
/// phases and orchestrator/operator rows. Opaque, so the curve and spine
/// overlapping where they meet don't stack into a brighter pixel.
pub(crate) fn rail_color() -> Hsla {
    let (base, ink) = (background_base().to_rgb(), content(1.).to_rgb());
    let mix = |b: f32, i: f32| b + (i - b) * 0.14;
    gpui::Rgba {
        r: mix(base.r, ink.r),
        g: mix(base.g, ink.g),
        b: mix(base.b, ink.b),
        a: 1.,
    }
    .into()
}
/// Apply to surrounding chrome, leaving the content on the window's glass.
pub(crate) fn inset_chrome_wash() -> Hsla {
    content(0.05)
}
pub(crate) fn inset_pane_fill() -> Hsla {
    TOKENS
        .with(|tokens| tokens.borrow().as_ref().map(|t| t.inset_pane))
        .unwrap_or_else(pane_fill)
}
/// Behind the chat in the classic layouts, whose solid panes match the window.
pub(crate) fn classic_pane_fill() -> Hsla {
    if window_glass() {
        inset_pane_fill()
    } else {
        pane_fill()
    }
}
/// Behind code, changes and the terminal: nothing shows through. Solid themes
/// already have a solid pane there.
pub(crate) fn code_fill() -> Hsla {
    if window_glass() {
        background_base()
    } else {
        gpui::transparent_black()
    }
}
/// One of the terminal's 16 colors, made readable as text.
pub(crate) fn terminal_text(index: usize) -> Option<u32> {
    TOKENS.with(|t| t.borrow().as_ref().map(|t| t.terminal[index]))
}
pub(crate) fn section_label(label: &'static str) -> Div {
    div()
        .h(px(28.))
        .px_2()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap_1()
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(content(0.5))
        .child(div().flex_1().child(label))
}
pub(crate) fn icon(path: &'static str, side: f32) -> Svg {
    svg()
        .path(path)
        .size(px(side))
        .text_color(content(0.5))
        .flex_shrink_0()
}
/// A provider's brand fill for its icon tile, top and bottom of a gentle
/// gradient. `None` for a multicolour logo that keeps a light tile.
pub(crate) fn provider_tile(provider: &str) -> Option<(Hsla, Hsla)> {
    let (top, bottom) = match provider {
        "claude" => (0xE3876A, 0xD06A49),
        "antigravity" => return None,
        // The violet-to-pink of its mark.
        "omp" => (0xC45BE0, 0x8A5CF2),
        "cursor" | "grok" | "pi" | "fx" => (0x343434, 0x161616),
        "opencode" => (0x3B3636, 0x1F1C1C),
        "hermes" | "devin" => (0x3A3A3E, 0x1E1E22),
        // Codex: the blue of its mark's gradient.
        _ => (0x7A8CFF, 0x4048FF),
    };
    Some((rgb(top).into(), rgb(bottom).into()))
}

/// The provider's mark in white, to sit on its [`provider_tile`] colour.
/// A multicolour logo sits on a neutral tile in that tile's ink.
pub(crate) fn provider_glyph(provider: &str, side: f32) -> AnyElement {
    let (path, scale) = match provider {
        // A multicolour logo on a neutral tile: one colour, like the rest.
        "antigravity" => {
            return svg()
                .path("antigravity.svg")
                .size(px(side))
                .text_color(crate::tab_tile::tile_ink())
                .flex_shrink_0()
                .into_any_element();
        }
        // Codex's mark without the white disc behind it, so the prompt cut
        // out of it shows the tile's colour.
        "codex" => ("codex-glyph.svg", 1.),
        "claude" => ("claude.svg", 1.),
        "cursor" => ("cursor.svg", 1.),
        "grok" => ("grok.svg", 1.),
        "opencode" => ("opencode.svg", 1.),
        "pi" => ("pi.svg", 1.),
        "omp" => ("omp.svg", 1.),
        "fx" => ("fx.svg", 1.),
        "hermes" => ("hermes.svg", 0.72),
        "devin" => ("devin.svg", 0.88),
        _ => ("codex-glyph.svg", 1.),
    };
    svg()
        .path(path)
        .size(px(side * scale))
        .text_color(gpui::white())
        .flex_shrink_0()
        .into_any_element()
}

pub(crate) fn provider_icon(provider: &str, side: f32) -> Div {
    let (path, monochrome, scale) = match provider {
        "claude" => ("claude.svg", false, 1.),
        "cursor" => ("cursor.svg", true, 1.),
        "grok" => ("grok.svg", true, 1.),
        "opencode" => ("opencode.svg", true, 1.),
        "antigravity" => ("antigravity.svg", false, 1.),
        "pi" => ("pi.svg", true, 1.),
        "omp" => ("omp.svg", false, 1.),
        "fx" => ("fx.svg", true, 1.),
        "hermes" => ("hermes.svg", true, 0.72),
        "devin" => ("devin.svg", true, 0.88),
        _ => ("codex.svg", false, 1.),
    };
    // Like React's currentColor / CSS masks, GPUI's SVG mask follows the theme.
    // Image rendering preserves brand colors but has no inherited currentColor.
    let mark = if monochrome {
        svg()
            .path(path)
            .size(px(side * scale))
            .text_color(content(1.))
            .flex_shrink_0()
            .into_any_element()
    } else {
        img(path).size(px(side)).flex_shrink_0().into_any_element()
    };
    div()
        .size(px(side))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(mark)
}
pub(crate) fn icon_button(
    id: &'static str,
    label: &'static str,
    path: &'static str,
) -> Stateful<Div> {
    icon_button_hover(id, label, path, 0.1)
}
pub(crate) fn icon_button_hover(
    id: &'static str,
    label: &'static str,
    path: &'static str,
    hover_alpha: f32,
) -> Stateful<Div> {
    chrome_button(id, label, path, true, hover_alpha)
}
pub(crate) fn icon_button_enabled(
    id: &'static str,
    label: &'static str,
    path: &'static str,
    enabled: bool,
) -> Stateful<Div> {
    chrome_button(id, label, path, enabled, 0.1)
}
fn chrome_button(
    id: &'static str,
    label: &'static str,
    path: &'static str,
    enabled: bool,
    hover_alpha: f32,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .group("chrome-button")
        .cursor_pointer()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded_md()
        .text_color(content(if enabled { 0.5 } else { 0.25 }))
        .when(enabled, |d| {
            d.hover(|s| s.bg(content(hover_alpha)).text_color(content(1.)))
        })
        .child(
            icon(path, 14.)
                .text_color(content(if enabled { 0.5 } else { 0.25 }))
                .when(enabled, |i| {
                    i.group_hover("chrome-button", |s| s.text_color(content(1.)))
                }),
        )
}
// `.primary-action` paints with literal white and black, not theme ink.
pub(crate) fn white(alpha: f32) -> Hsla {
    gpui::hsla(0., 0., 1., alpha)
}
pub(crate) fn black(alpha: f32) -> Hsla {
    gpui::hsla(0., 0., 0., alpha)
}

const SYNTAX_KEYS: [&str; 11] = [
    "keyword", "callable", "string", "type", "tag", "number", "comment", "property", "meta",
    "invalid", "heading",
];
fn syntax_palette(light: bool) -> [u32; 11] {
    static PALETTES: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    let palettes = PALETTES.get_or_init(|| {
        serde_json::from_str(include_str!("../assets/editor-palettes.json"))
            .expect("bundled editor palettes")
    });
    let palette = &palettes["default"][if light { "light" } else { "dark" }];
    SYNTAX_KEYS.map(|key| {
        u32::from_str_radix(
            palette[key]
                .as_str()
                .unwrap_or("#ebebeb")
                .trim_start_matches('#'),
            16,
        )
        .unwrap_or(0xebebeb)
    })
}
pub(crate) fn syntax_color(kind: &str) -> Hsla {
    let name = kind
        .strip_prefix("var(--syntax-")
        .and_then(|s| s.strip_suffix(')'));
    let index = if kind == "var(--color-markdown-heading)" {
        Some(10)
    } else {
        name.and_then(|name| SYNTAX_KEYS.iter().position(|key| *key == name))
    };
    index.map_or_else(
        || content(1.),
        |index| {
            let color = TOKENS
                .with(|t| t.borrow().as_ref().map(|t| t.syntax[index]))
                .unwrap_or_else(|| syntax_palette(false)[index]);
            rgb(color).into()
        },
    )
}

fn diff_palette(name: &str, light: bool) -> [u32; 4] {
    match (name, light) {
        ("colorblind", false) => [0x388bfd, 0xdb6d28, 0x79c0ff, 0xffa657],
        ("colorblind", true) => [0x0969da, 0xbc4c00, 0x0550ae, 0x953800],
        ("high-contrast", false) => [0x58a6ff, 0xf0883e, 0xcae8ff, 0xffdfb6],
        ("high-contrast", true) => [0x0550ae, 0x953800, 0x032563, 0x471700],
        (_, true) => [0x10b981, 0xf43f5e, 0x047857, 0xbe123c],
        _ => [0x10b981, 0xf43f5e, 0x6ee7b7, 0xfda4af],
    }
}
pub(crate) fn diff_foreground(add: bool) -> Hsla {
    let index = if add { 2 } else { 3 };
    let color = TOKENS
        .with(|t| t.borrow().as_ref().map(|t| t.diff[index]))
        .unwrap_or_else(|| diff_palette("default", false)[index]);
    rgb(color).into()
}
pub(crate) fn diff_background(add: bool, gutter: bool) -> Hsla {
    let index = if add { 0 } else { 1 };
    let (color, strong) = TOKENS
        .with(|t| t.borrow().as_ref().map(|t| (t.diff[index], t.diff_strong)))
        .unwrap_or((diff_palette("default", false)[index], false));
    let mut color: Hsla = rgb(color).into();
    color.a = diff_wash(gutter, strong);
    color
}
fn diff_wash(gutter: bool, strong: bool) -> f32 {
    match (gutter, strong) {
        (true, true) => 0.35,
        (true, false) => 0.25,
        (false, true) => 0.28,
        _ => 0.15,
    }
}

#[cfg(test)]
mod composer_tests {
    use super::*;

    #[test]
    fn composer_surface_matches_react_dark_ink_and_solid_light_background() {
        struct Restore(Option<Tokens>);
        impl Drop for Restore {
            fn drop(&mut self) {
                TOKENS.with(|tokens| *tokens.borrow_mut() = self.0);
            }
        }
        let _restore = Restore(TOKENS.with(|tokens| *tokens.borrow()));
        let mut preferences = crate::settings::Preferences::default();
        configure(&preferences, false);
        assert_eq!(composer_fill(), content(0.03));
        assert_eq!(composer_blur(), 24.);
        assert_eq!(composer_border(false), content(0.1));
        assert_eq!(composer_border(true), content(0.2));

        preferences.theme = "light".into();
        preferences.glass_light = "clear-blue".into();
        configure(&preferences, false);
        assert_eq!(composer_fill(), rgb(0xd3e9fc).into());
        assert_eq!(composer_blur(), 0.);
        assert_eq!(composer_border(false), content(0.1));
        assert_eq!(composer_border(true), content(0.2));
    }

    #[test]
    fn project_colors_replace_the_app_colors_and_blend_in() {
        let preferences = crate::settings::Preferences::default();
        configure(&preferences, false);
        let app_accent = accent_color();
        let theme = monocode_core::project_appearance::ProjectTheme {
            accent_color: Some("#ef4444".into()),
            glass: Some("purple".into()),
        };
        assert!(configure_project(&preferences, Some(&theme), false, true));
        assert!(tweening());
        // The blend starts from the colors on screen.
        assert_eq!(accent_color(), app_accent);
        std::thread::sleep(TWEEN_LENGTH);
        configure_project(&preferences, Some(&theme), false, true);
        assert!(!tweening());
        // Lightened until it shows on the glass, but still the picked red.
        for color in [accent_color(), picked_accent()] {
            assert!((color.h - Hsla::from(rgb(0xef4444)).h).abs() < 0.001);
        }
        assert_eq!(background_base(), rgb(0x25163f).into());
        // Without animation the app colors return at once.
        assert!(configure_project(&preferences, None, false, false));
        assert!(!tweening());
        assert_eq!(accent_color(), app_accent);
    }

    /// Paints with `preferences` for the length of `check`.
    fn with_theme(preferences: &crate::settings::Preferences, check: impl FnOnce()) {
        let saved = TOKENS.with(|tokens| *tokens.borrow());
        configure(preferences, false);
        check();
        TOKENS.with(|tokens| *tokens.borrow_mut() = saved);
    }
    /// `color` as it looks once painted on `surface`.
    fn painted(color: Hsla, surface: Hsla) -> Hsla {
        let (c, s) = (color.to_rgb(), surface.to_rgb());
        let mix = |c: f32, s: f32| s + (c - s) * color.a;
        gpui::Rgba {
            r: mix(c.r, s.r),
            g: mix(c.g, s.g),
            b: mix(c.b, s.b),
            a: 1.,
        }
        .into()
    }

    /// Every built-in theme, some picked colors, and each of them solid and as
    /// clear as it can be.
    fn every_theme() -> Vec<crate::settings::Preferences> {
        let ids = crate::settings::GLASS_THEMES.iter().map(|(id, ..)| *id);
        ids.chain(["#fff6b0", "#3a9a3a", "#050505", "#00b469", "#ff0000"])
            .flat_map(|id| {
                [None, Some(0), Some(50)].map(|clear| crate::settings::Preferences {
                    glass_dark: id.into(),
                    glass_clear: clear,
                    ..Default::default()
                })
            })
            .collect()
    }

    #[test]
    fn text_and_colors_read_on_every_theme_over_any_desktop() {
        for preferences in every_theme() {
            let name = format!("{} {:?}", preferences.glass_dark, preferences.glass_clear);
            with_theme(&preferences, || {
                for desktop in [black(1.), white(1.)] {
                    let page = painted(shell_fill(), desktop);
                    let card = painted(content(0.05), page);
                    for surface in [page, card, floating_fill()] {
                        for alpha in [0.3, 0.35, 0.4, 0.5, 0.6, 0.8, 1.] {
                            let ratio = contrast(painted(content(alpha), surface), surface);
                            assert!(ratio >= 4.45, "{name}: text {alpha} is {ratio}:1");
                        }
                        let ratio = contrast(accent_color(), surface);
                        assert!(ratio >= 4.45, "{name}: accent is {ratio}:1");
                        for color in [0xf87171, 0xfbbf24, 0x34d399, 0xfca5a5, 0x7dd3fc] {
                            let ratio = contrast(signal(color), surface);
                            assert!(ratio >= 4.45, "{name}: {color:06x} is {ratio}:1");
                        }
                        for add in [true, false] {
                            let ratio = contrast(diff_foreground(add), surface);
                            assert!(ratio >= 4.45, "{name}: diff {add} is {ratio}:1");
                        }
                    }
                }
            });
        }
    }

    #[test]
    fn code_and_terminal_text_read_on_every_theme() {
        for mut preferences in every_theme() {
            for palette in ["default", "colorblind", "high-contrast"] {
                preferences.diff_palette = palette.into();
                let name = format!(
                    "{} {:?} {palette}",
                    preferences.glass_dark, preferences.glass_clear
                );
                with_theme(&preferences, || {
                    let solid = painted(code_fill(), background_base());
                    let line = |add| painted(diff_background(add, false), solid);
                    let chat = [black(1.), white(1.)].map(|desktop| {
                        let page = painted(inset_pane_fill(), painted(shell_fill(), desktop));
                        painted(content(0.05), page)
                    });
                    let surfaces = [solid, line(true), line(false), chat[0], chat[1]];
                    for key in SYNTAX_KEYS {
                        let color = syntax_color(&format!("var(--syntax-{key})"));
                        for surface in surfaces {
                            let ratio = contrast(color, surface);
                            assert!(ratio >= 4.4, "{name}: {key} is {ratio}:1");
                        }
                    }
                    for add in [true, false] {
                        let strip = painted(diff_background(add, true), line(add));
                        let ratio = contrast(diff_foreground(add), strip);
                        assert!(ratio >= 4.4, "{name}: changed line number is {ratio}:1");
                    }
                    for index in (1..=6).chain(8..=14) {
                        let color = rgb(terminal_text(index).unwrap()).into();
                        let ratio = contrast(color, solid);
                        assert!(ratio >= 4.4, "{name}: terminal {index} is {ratio}:1");
                    }
                });
            }
        }
    }

    #[test]
    fn chat_shows_six_percent_of_the_desktop_and_code_none() {
        for (id, ..) in crate::settings::GLASS_THEMES {
            let preferences = crate::settings::Preferences {
                glass_dark: id.into(),
                ..Default::default()
            };
            with_theme(&preferences, || {
                if !window_glass() {
                    return;
                }
                let showing = (1. - shell_fill().a) * (1. - inset_pane_fill().a);
                assert!((showing - 0.06).abs() < 0.001, "{id}: {showing}");
                assert_eq!(classic_pane_fill(), inset_pane_fill());
                assert_eq!(code_fill().a, 1.);
            });
        }
    }

    #[test]
    fn code_reads_on_light_themes() {
        let saved = TOKENS.with(|tokens| *tokens.borrow());
        let mut p = crate::settings::Preferences {
            theme: "dark".into(),
            ..Default::default()
        };
        configure(&p, false);
        assert_eq!(code_color(0xd4d4d4), rgb(0xd4d4d4).into());
        p.theme = "light".into();
        configure(&p, true);
        for color in [0xd4d4d4, 0xdcdcaa, 0xce9178, 0x9cdcfe] {
            assert!(contrast(code_color(color), rgb(0xd6d6d6).into()) >= 4.5);
        }
        TOKENS.with(|tokens| *tokens.borrow_mut() = saved);
    }

    #[test]
    fn the_theme_decides_light_dark_and_glass() {
        let mut preferences = crate::settings::Preferences {
            theme: "system".into(),
            ..Default::default()
        };
        let saved = TOKENS.with(|tokens| *tokens.borrow());
        configure(&preferences, true);
        assert!(is_light());
        assert_eq!(window_glass(), GLASS_PLATFORM);
        configure(&preferences, false);
        assert!(!is_light());
        assert_eq!(background_base(), rgb(0x090b0e).into());

        let project = monocode_core::project_appearance::ProjectTheme {
            glass: Some("clear-blue".into()),
            ..Default::default()
        };
        configure_project(&preferences, Some(&project), false, false);
        assert!(is_light(), "a light project theme in dark mode");

        preferences.glass_clear = Some(0);
        configure(&preferences, false);
        assert!(!window_glass());
        assert_eq!(shell_fill().a, 1.);
        TOKENS.with(|tokens| *tokens.borrow_mut() = saved);
    }

    #[test]
    fn the_send_button_keeps_the_approved_color() {
        for (id, _, theme) in crate::settings::GLASS_THEMES {
            let preferences = crate::settings::Preferences {
                glass_dark: id.into(),
                ..Default::default()
            };
            with_theme(&preferences, || {
                let (fill, ink) = primary_action(true);
                assert_eq!(fill, rgb(theme.button).into(), "{id}");
                assert!(contrast(fill, ink) >= 4.5, "{id}");
            });
        }
    }

    #[test]
    fn a_switch_shows_with_any_accent() {
        for (theme, ..) in crate::settings::GLASS_THEMES {
            for accent in [None, Some("#ffffff"), Some("#000000"), Some("#ffee00")] {
                let preferences = crate::settings::Preferences {
                    glass_dark: theme.into(),
                    accent_color: accent.map(Into::into),
                    ..Default::default()
                };
                with_theme(&preferences, || {
                    let (track, knob) = switch_colors(true);
                    assert!(
                        contrast(track, background_base()) >= 3.,
                        "{theme} {accent:?}"
                    );
                    assert!(contrast(track, knob) >= 1.6, "{theme} {accent:?} knob");
                });
            }
        }
    }
}
