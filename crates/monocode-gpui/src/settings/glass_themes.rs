//! HyprCode's three themes: grey, black and white.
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
pub(crate) const GLASS_THEMES: [(&str, &str, GlassTheme); 3] = [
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

/// The theme with the saved `id`.
pub(crate) fn find(id: &str) -> Option<GlassTheme> {
    let (.., theme) = GLASS_THEMES.iter().find(|(known, ..)| *known == id)?;
    Some(*theme)
}

impl GlassTheme {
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

    #[test]
    fn solid_glass_allows_fainter_text() {
        // The table in docs/plans/2.7-glass-and-themes.md.
        let expected = [
            ("grey", 0.81, 0.55),
            ("black", 0.63, 0.48),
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
}
