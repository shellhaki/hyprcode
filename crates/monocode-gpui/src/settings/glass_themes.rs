//! HyprCode's glass themes and the formula that turns one color into a theme.
//! The values are the approved ones in site/DESIGN.md; ask before changing them.
//!
//! The desktop shows through the glass, so text is measured over a black and a
//! white desktop. Every other desktop falls between the two.
use crate::theme::{READABLE, contrast};
use gpui::{Hsla, Rgba, rgb};

/// The strength of the wash that cards paint on the glass.
const CARD: f32 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GlassTheme {
    /// Dark text on pale glass, rather than pale text on dark glass.
    pub light: bool,
    pub glass: u32,
    /// How much of the desktop the glass covers, from 0 to 1.
    pub tint: f32,
    pub text: u32,
    pub quiet_text: u32,
    pub button: u32,
}

/// Saved id, name on screen and colors.
pub(crate) const GLASS_THEMES: [(&str, &str, GlassTheme); 6] = [
    (
        "clear-blue",
        "Clear Blue",
        GlassTheme {
            light: true,
            glass: 0xd3e9fc,
            tint: 0.72,
            text: 0x0b2036,
            quiet_text: 0x203e58,
            button: 0x0b66d8,
        },
    ),
    (
        "black",
        "Black",
        GlassTheme {
            light: false,
            glass: 0x090b0e,
            tint: 0.8,
            text: 0xf1f4f8,
            quiet_text: 0xc5ccd5,
            button: 0x6cb2ff,
        },
    ),
    (
        "grey",
        "Grey",
        GlassTheme {
            light: false,
            glass: 0x282b30,
            tint: 0.8,
            text: 0xf2f3f5,
            quiet_text: 0xd0d3d8,
            button: 0xb9c2ce,
        },
    ),
    (
        "red",
        "Red",
        GlassTheme {
            light: false,
            glass: 0x3a0f16,
            tint: 0.8,
            text: 0xfff0f1,
            quiet_text: 0xeccace,
            button: 0xff8d95,
        },
    ),
    (
        "purple",
        "Purple",
        GlassTheme {
            light: false,
            glass: 0x25163f,
            tint: 0.8,
            text: 0xf6f1ff,
            quiet_text: 0xd8cbee,
            button: 0xbd9bff,
        },
    ),
    (
        "white",
        "White",
        GlassTheme {
            light: true,
            glass: 0xffffff,
            tint: 0.76,
            text: 0x14181d,
            quiet_text: 0x3a424c,
            button: 0x14181d,
        },
    ),
];

/// The theme saved as `saved`: a built-in id, or a picked color as `#rrggbb`.
pub(crate) fn find(saved: &str) -> Option<GlassTheme> {
    if let Some((.., theme)) = GLASS_THEMES.iter().find(|(id, ..)| *id == saved) {
        return Some(*theme);
    }
    let digits = saved.strip_prefix('#')?;
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(digits, 16).ok().map(custom))
        .flatten()
}

/// A full theme from any color. Pale colors make a light theme, the rest a
/// dark one. The glass is made paler or darker, but keeps the color's hue.
pub(crate) fn custom(color: u32) -> GlassTheme {
    let picked: Hsla = rgb(color).into();
    let shade = |most_saturation: f32, lightness: f32| {
        hex(gpui::hsla(picked.h, picked.s.min(most_saturation), lightness, 1.).to_rgb())
    };
    let light = picked.l >= 0.6;
    let mut theme = if light {
        GlassTheme {
            light,
            glass: shade(1., picked.l.max(0.88)),
            tint: 0.76,
            text: shade(0.45, 0.11),
            quiet_text: shade(0.35, 0.21),
            button: shade(1., 0.36),
        }
    } else {
        GlassTheme {
            light,
            glass: shade(1., picked.l.min(0.16)),
            tint: 0.8,
            text: shade(0.45, 0.96),
            quiet_text: shade(0.35, 0.84),
            button: shade(1., 0.72),
        }
    };
    theme.thicken();
    theme
}

/// `color` with just enough lightness changed to make a light or dark theme.
pub(crate) fn for_mode(color: u32, light: bool) -> u32 {
    if custom(color).light == light {
        return color;
    }
    let mut color: Hsla = rgb(color).into();
    color.l = if light { 0.62 } else { 0.58 };
    hex(color.to_rgb())
}

impl GlassTheme {
    /// How much of the desktop shows, in percent.
    pub(crate) fn clear_percent(&self) -> u32 {
        ((1. - self.tint) * 100.).round() as u32
    }
    /// The glass over a black and over a white desktop.
    fn surfaces(&self) -> [Rgba; 2] {
        [0x000000, 0xffffff].map(|desktop| mix(rgb(desktop), rgb(self.glass), self.tint))
    }
    /// Covers more of the desktop until quiet text reads on the glass.
    fn thicken(&mut self) {
        while self.contrast(self.quiet_text) < READABLE && self.tint < 1. {
            self.tint = (self.tint + 0.02).min(1.);
        }
    }
    /// The same theme with `percent` of the desktop showing, or less where
    /// text would stop being readable.
    pub(crate) fn see_through(mut self, percent: u32) -> Self {
        self.tint = 1. - percent.min(100) as f32 / 100.;
        self.thicken();
        self
    }
    /// The lowest contrast `color` has on the bare glass.
    pub(crate) fn contrast(&self, color: u32) -> f32 {
        self.surfaces()
            .map(|surface| contrast(rgb(color).into(), surface.into()))
            .into_iter()
            .fold(f32::INFINITY, f32::min)
    }
    /// How strongly to paint the glass again so that `percent` of the desktop
    /// stays visible. Zero if the window already shows no more than that.
    pub(crate) fn coat(&self, percent: f32) -> f32 {
        let showing = 1. - self.tint;
        if showing > 0. {
            (1. - percent / 100. / showing).max(0.)
        } else {
            0.
        }
    }
    /// A card over the desktop that makes text hardest to read: black under
    /// dark text, white under pale text.
    pub(crate) fn hardest_surface(&self) -> Hsla {
        let [black, white] = self.surfaces();
        let surface = if self.light { black } else { white };
        mix(surface, rgb(self.text), CARD).into()
    }
    /// The faintest strength, in whole percents, at which the text color still
    /// reads on a card. `None` if even full strength is too faint.
    pub(crate) fn weakest_text(&self) -> Option<f32> {
        let text = rgb(self.text);
        let cards = self.surfaces().map(|surface| mix(surface, text, CARD));
        (1..=100)
            .map(|percent| percent as f32 / 100.)
            .find(|strength| {
                cards.iter().all(|card| {
                    contrast(mix(*card, text, *strength).into(), (*card).into()) >= READABLE
                })
            })
    }
}

/// `over` painted on `under` at `strength`.
pub(crate) fn mix(under: Rgba, over: Rgba, strength: f32) -> Rgba {
    let channel = |under: f32, over: f32| under + (over - under) * strength;
    Rgba {
        r: channel(under.r, over.r),
        g: channel(under.g, over.g),
        b: channel(under.b, over.b),
        a: 1.,
    }
}
pub(crate) fn hex(color: Rgba) -> u32 {
    [color.r, color.g, color.b]
        .into_iter()
        .fold(0, |hex, channel| {
            (hex << 8) | (channel.clamp(0., 1.) * 255.).round() as u32
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_themes_read_over_any_desktop() {
        for (id, _, theme) in GLASS_THEMES {
            for color in [theme.text, theme.quiet_text] {
                let ratio = theme.contrast(color);
                assert!(ratio >= READABLE, "{id}: {color:06x} is {ratio}:1");
            }
        }
    }

    /// Each color must give the theme the approved formula gives, `custom()`
    /// in site/proposal/index.html.
    #[test]
    fn a_picked_color_matches_the_approved_formula() {
        let cases = [
            (0x2fbfa5, (0x104139, 0xf0f9f8, 0xc8e4df, 0x8ce3d3)),
            (0xfff6b0, (0xfff8c2, 0x29260f, 0x484423, 0xb8a300)),
            (0x3a9a3a, (0x163b16, 0xf0f9f0, 0xc8e4c8, 0x97d897)),
            (0x050505, (0x050505, 0xf5f5f5, 0xd6d6d6, 0xb8b8b8)),
            (0xffffff, (0xffffff, 0x1c1c1c, 0x363636, 0x5c5c5c)),
            (0xff0000, (0x520000, 0xf9f0f0, 0xe4c8c8, 0xff7070)),
            (0x0000ff, (0x000052, 0xf0f0f9, 0xc8c8e4, 0x7070ff)),
            (0x8a8a8a, (0x292929, 0xf5f5f5, 0xd6d6d6, 0xb8b8b8)),
        ];
        for (color, expected) in cases {
            let t = custom(color);
            let made = (t.glass, t.text, t.quiet_text, t.button);
            assert_eq!(made, expected, "{color:06x}");
            assert_eq!(t.tint, if t.light { 0.76 } else { 0.8 }, "{color:06x}");
        }
    }

    #[test]
    fn every_picked_color_makes_a_readable_theme() {
        for r in (0..=255).step_by(15) {
            for g in (0..=255).step_by(15) {
                for b in (0..=255).step_by(15) {
                    let color = r << 16 | g << 8 | b;
                    let theme = custom(color);
                    for text in [theme.text, theme.quiet_text] {
                        let ratio = theme.contrast(text);
                        assert!(ratio >= READABLE, "{color:06x}: {text:06x} is {ratio}:1");
                    }
                    assert!(
                        theme.weakest_text().is_some(),
                        "{color:06x}: text on a card"
                    );
                }
            }
        }
    }

    #[test]
    fn solid_glass_allows_fainter_text() {
        // The table in docs/plans/2.7-glass-and-themes.md.
        let expected = [
            ("clear-blue", 0.81, 0.65),
            ("black", 0.63, 0.48),
            ("grey", 0.81, 0.55),
            ("red", 0.71, 0.51),
            ("purple", 0.72, 0.51),
            ("white", 0.69, 0.6),
        ];
        for ((id, _, theme), (name, clear, solid)) in GLASS_THEMES.into_iter().zip(expected) {
            assert_eq!(id, name);
            assert_eq!(theme.weakest_text(), Some(clear), "{id}");
            let theme = GlassTheme { tint: 1., ..theme };
            assert_eq!(theme.weakest_text(), Some(solid), "{id} solid");
        }
    }

    #[test]
    fn text_too_close_to_the_glass_has_no_readable_strength() {
        let mut theme = GLASS_THEMES[1].2;
        theme.text = theme.glass;
        assert_eq!(theme.weakest_text(), None);
    }

    #[test]
    fn see_through_stops_before_text_is_lost() {
        for (id, _, theme) in GLASS_THEMES {
            assert_eq!(theme.see_through(0).tint, 1., "{id}");
            for percent in [5, 25, 50, 100, 999] {
                let clear = theme.see_through(percent);
                assert!(clear.tint >= 1. - percent.min(100) as f32 / 100., "{id}");
                assert!(clear.contrast(clear.quiet_text) >= READABLE, "{id}");
            }
        }
    }

    #[test]
    fn a_hard_to_read_color_gets_thicker_glass() {
        let tint = custom(0x00b469).tint;
        assert!((tint - 0.84).abs() < 0.001, "{tint}");
    }
}

#[cfg(test)]
mod mode_tests {
    use super::*;

    #[test]
    fn a_color_fits_the_mode_it_was_picked_for() {
        for color in [0x000000, 0xffffff, 0xff0000, 0x2f9e6e, 0x808080, 0xfff6b0] {
            for light in [true, false] {
                assert_eq!(custom(for_mode(color, light)).light, light, "{color:06x}");
            }
            let light = custom(color).light;
            assert_eq!(for_mode(color, light), color, "already fits");
        }
    }
}
