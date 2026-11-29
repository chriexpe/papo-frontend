//! Role colours as drawn (`docs/design.md` §4, Role colours): a name's ink and a role chip's
//! fill, each fitted to its floors once per role colour and palette, so a view reads them
//! without searching the gamut on every frame.
//!
//! Owns only the memo; the fitting is `floors`', which colour a role has is the SDK's
//! (`MemberItem::name_colour`).

use std::cell::RefCell;
use std::collections::HashMap;

use rune::Color;

use super::Palette;
use super::colour::srgb8;
use super::floors;

/// The most role colours kept for one palette; past it the memo starts again.
const MAX_INKS: usize = 256;

/// What a role colour is drawn as.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Use {
    /// A name in the colour: `floors::role_name`.
    Name,
    /// A role chip filled with it: `floors::role_chip`.
    Chip,
}

/// The colours fitted for one palette.
#[derive(Default)]
struct Memo {
    palette: Option<Palette>,
    inks: HashMap<([u8; 3], Use), Color>,
}

thread_local! {
    // Views run on the UI thread; the memo only spares the search, the ink is the same either
    // way.
    static MEMO: RefCell<Memo> = RefCell::default();
}

/// The colour a name in the role colour `rgb` (8-bit sRGB) draws in on `palette`.
pub(crate) fn role_ink(rgb: [u8; 3], palette: &Palette) -> Color {
    fitted(rgb, Use::Name, palette)
}

/// The fill of a chip naming a role whose colour is `rgb` (8-bit sRGB) on `palette`.
pub(crate) fn role_chip_fill(rgb: [u8; 3], palette: &Palette) -> Color {
    fitted(rgb, Use::Chip, palette)
}

fn fitted(rgb: [u8; 3], used: Use, palette: &Palette) -> Color {
    MEMO.with_borrow_mut(|memo| {
        if memo.palette.as_ref() != Some(palette) || memo.inks.len() >= MAX_INKS {
            memo.palette = Some(*palette);
            memo.inks.clear();
        }
        *memo.inks.entry((rgb, used)).or_insert_with(|| match used {
            Use::Name => floors::role_name(srgb8(rgb), palette),
            Use::Chip => floors::role_chip(srgb8(rgb), palette),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::{role_chip_fill, role_ink};
    use crate::design::{Palette, Theme, contrast};

    #[test]
    fn a_role_ink_is_the_fitted_colour_and_follows_the_palette() {
        let green = [0x61, 0xcb, 0x7c];
        let graphite = Palette::new(Theme::Graphite);
        let light = Palette::new(Theme::Light);
        let on_graphite = role_ink(green, &graphite);
        assert_eq!(
            role_ink(green, &graphite),
            on_graphite,
            "the same ink again"
        );
        let on_light = role_ink(green, &light);
        assert_ne!(on_light, on_graphite, "another palette fits again");
        assert!(contrast(on_light, light.surface_content) >= 4.5);
        assert_eq!(role_ink(green, &graphite), on_graphite, "and back");
    }

    #[test]
    fn a_role_chip_takes_its_role_hue_and_its_text_reads() {
        let green = [0x61, 0xcb, 0x7c];
        for theme in [Theme::Graphite, Theme::Light] {
            let palette = Palette::new(theme);
            let fill = role_chip_fill(green, &palette);
            assert_ne!(
                fill,
                role_ink(green, &palette),
                "a chip and a name are fitted apart"
            );
            assert!(contrast(palette.text_secondary, fill) >= 7.0, "{theme:?}");
            let [_, a, b, _] = fill.to_oklab();
            let hue = b.atan2(a).to_degrees().rem_euclid(360.0);
            assert!(
                (hue - 145.0).abs() < 15.0,
                "{theme:?} keeps the green's hue: {hue}"
            );
        }
    }
}
