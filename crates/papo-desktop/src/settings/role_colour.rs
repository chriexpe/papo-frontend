//! A role's Colour (`docs/design.md` §8, D11 administration decisions, Christian 2026-12-03):
//! a row of swatches as the quick picker (No colour, then the palette) and a custom swatch at
//! the end that opens the disc for one colour, with the colour's field under it.
//!
//! A role colour reaches a name as its hue and vividness only: the lightness is fitted to each
//! surface (§4, Role colours). So the disc's point, a hue and a vividness, is the whole colour,
//! saved as `#RRGGBB` at the disc's own lightness; a colour typed or set elsewhere lands on the
//! disc at its hue and vividness.
//!
//! Owns the palette, the conversions and the rows' look; saving is the shell's
//! (`shell/server_settings_roles.rs`).

use papo_sdk::Uuid;
use rune::{Color, El, col, el, icon, row, text};

use super::{PageId, RowId};
use crate::design::settings::{SWATCH_PT, SWATCH_RADIUS, SWATCH_RING_PT};
use crate::design::{BUTTON_DISABLED_OPACITY, FIELD_OUTLINE_PT};
use crate::design::{
    BackgroundColour, FOCUS_RING_PT, Look, ROW_ICON_PT, SPACE_MD, TYPE_BODY_MEDIUM, TYPE_CAPTION,
};
use crate::icons::{CHEVRON_RIGHT, MINUS, PALETTE};
use crate::shell::Shell;
use crate::strings;

/// A palette colour: as the backend stores it, and its name.
type Named = (&'static str, fn() -> &'static str);

/// The palette.
pub(crate) const PALETTE_COLOURS: [Named; 10] = [
    ("#E5484D", strings::server_colour_red),
    ("#F76B15", strings::server_colour_orange),
    ("#FFC53D", strings::server_colour_yellow),
    ("#46A758", strings::server_colour_green),
    ("#12A594", strings::server_colour_teal),
    ("#0090FF", strings::server_colour_blue),
    ("#3E63DD", strings::server_colour_indigo),
    ("#8E4EC6", strings::server_colour_purple),
    ("#D6409F", strings::server_colour_pink),
    ("#8B8D98", strings::server_colour_grey),
];

/// The colour's name for `colour`: the palette's, its `#RRGGBB` when it is a custom one, or
/// "No colour".
pub(crate) fn colour_name(colour: Option<&str>) -> String {
    let Some(colour) = colour.filter(|colour| !colour.is_empty()) else {
        return strings::server_colour_none().to_owned();
    };
    palette_entry(colour).map_or_else(
        || colour.to_ascii_uppercase(),
        |(_, name)| name().to_owned(),
    )
}

fn palette_entry(colour: &str) -> Option<Named> {
    PALETTE_COLOURS
        .iter()
        .copied()
        .find(|(hex, _)| hex.eq_ignore_ascii_case(colour))
}

/// A colour as the backend stores it, `#RRGGBB` (upper case here); none for anything else, so
/// what a server sends is never parsed further unless it is one.
pub(crate) fn stored_colour(colour: &str) -> Option<String> {
    let digits = colour.strip_prefix('#')?;
    (digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| format!("#{}", digits.to_ascii_uppercase()))
}

/// `#RRGGBB` for a point on the disc: its hue and vividness at the disc's lightness, as vivid
/// as a screen can show that hue ([`fitted`]).
pub(crate) fn hex_of(colour: BackgroundColour) -> String {
    let shown = super::colour_field::shown(fitted(colour)).hex();
    // `Color::hex` ends with the alpha: the backend takes `#RRGGBB`.
    shown.get(..7).unwrap_or(&shown).to_ascii_uppercase()
}

/// Where `#RRGGBB` (or `#RGB`) sits on the disc: its hue and how vivid it is; none when it isn't
/// a colour.
pub(crate) fn disc_point(colour: &str) -> Option<BackgroundColour> {
    let [_, a, b, _] = rune::color::hex(&stored_colour(colour)?)?.to_oklab();
    let chroma = a.hypot(b);
    Some(BackgroundColour {
        hue_degrees: b.atan2(a).to_degrees().rem_euclid(360.0),
        vividness: (chroma / super::colour_field::SHOWN_CHROMA).clamp(0.0, 1.0),
    })
}

/// `point` no more vivid than a screen can show its hue at the disc's lightness: past that,
/// sRGB clips the colour to another hue and vividness, and the dot would jump when saved.
pub(crate) fn fitted(point: BackgroundColour) -> BackgroundColour {
    BackgroundColour {
        vividness: point.vividness.min(most_vivid(point.hue_degrees)),
        ..point
    }
}

/// How vivid hue `hue_degrees` can be at the disc's lightness and still be an sRGB colour.
fn most_vivid(hue_degrees: f32) -> f32 {
    let shows = |vividness: f32| {
        in_srgb(
            super::colour_field::SHOWN_LIGHTNESS,
            super::colour_field::SHOWN_CHROMA * vividness,
            hue_degrees,
        )
    };
    if shows(1.0) {
        return 1.0;
    }
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..20 {
        let middle = f32::midpoint(low, high);
        if shows(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

/// Whether OKLCH `(lightness, chroma, hue_degrees)` is inside sRGB (Björn Ottosson's OKLab
/// matrices), unclipped.
fn in_srgb(lightness: f32, chroma: f32, hue_degrees: f32) -> bool {
    let (sin, cos) = hue_degrees.to_radians().sin_cos();
    let (green_red, blue_yellow) = (chroma * cos, chroma * sin);
    // The cone responses, then linear sRGB.
    let long = (lightness + 0.396_337_78 * green_red + 0.215_803_76 * blue_yellow).powi(3);
    let medium = (lightness - 0.105_561_346 * green_red - 0.063_854_17 * blue_yellow).powi(3);
    let short = (lightness - 0.089_484_18 * green_red - 1.291_485_5 * blue_yellow).powi(3);
    let red = 4.076_741_7 * long - 3.307_711_6 * medium + 0.230_969_94 * short;
    let green = -1.268_438 * long + 2.609_757_4 * medium - 0.341_319_38 * short;
    let blue = -0.004_196_086_3 * long - 0.703_418_6 * medium + 1.707_614_7 * short;
    let inside = |channel: f32| (-1e-4..=1.0 + 1e-4).contains(&channel);
    inside(red) && inside(green) && inside(blue)
}

/// `text` as the backend stores a colour (`#RRGGBB`): `#` optional, three digits doubled; none
/// when it isn't one.
pub(crate) fn typed_colour(text: &str) -> Option<String> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    let wide: String = match digits.len() {
        3 => digits.chars().flat_map(|c| [c, c]).collect(),
        6 => digits.to_owned(),
        _ => return None,
    };
    if !wide.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("#{}", wide.to_ascii_uppercase()))
}

/// Whether `text` can be saved in the colour's field: a colour, or nothing (no colour).
pub(crate) fn accepts_typed(text: &str) -> bool {
    text.trim().is_empty() || typed_colour(text).is_some()
}

/// The Colour row: its title and the current colour's name, the swatches under them; they
/// can't be pressed while `usable` is false (a call runs, or the role can't be changed).
pub(super) fn swatches(role: Uuid, current: Option<&str>, usable: bool, look: &Look) -> El {
    let id = RowId::RoleColour(role);
    let current = current.filter(|colour| !colour.is_empty());
    let custom = current.filter(|colour| palette_entry(colour).is_none());
    let name = colour_name(current);
    let mut picks = row()
        .flex_wrap()
        .gap(look.space(SPACE_MD))
        .role("radiogroup")
        .label(strings::server_role_colour())
        .focus_group()
        .child(swatch(
            format!("{}-none", id.key()),
            None,
            current.is_none(),
            strings::server_colour_none(),
            (Pick::Colour(role, None), usable),
            look,
        ));
    for (hex, colour_name) in PALETTE_COLOURS {
        let chosen = current.is_some_and(|current| current.eq_ignore_ascii_case(hex));
        picks = picks.child(swatch(
            format!("{}-{}", id.key(), hex.trim_start_matches('#')),
            rune::color::hex(hex),
            chosen,
            colour_name(),
            (Pick::Colour(role, Some(hex)), usable),
            look,
        ));
    }
    let custom_name = custom.map_or_else(
        || strings::server_colour_custom().to_owned(),
        |colour| format!("{}, {colour}", strings::server_colour_custom()),
    );
    picks = picks.child(swatch(
        format!("{}-custom", id.key()),
        custom.and_then(rune::color::hex),
        custom.is_some(),
        &custom_name,
        (Pick::Custom(role), usable),
        look,
    ));
    col()
        .key(id.key())
        .w_full()
        .py(look.space(crate::design::settings::ROW_PADDING))
        .px(crate::design::settings::ROW_INSET_PT)
        .gap(look.space(SPACE_MD))
        .child(
            col()
                .child(
                    text(strings::server_role_colour())
                        .font(look.font(TYPE_BODY_MEDIUM))
                        .color(look.palette.text_primary),
                )
                .child(
                    text(name)
                        .font(look.font(TYPE_CAPTION))
                        .color(look.palette.text_muted),
                ),
        )
        .child(picks)
}

/// What a swatch does when pressed.
#[derive(Clone, Copy)]
enum Pick {
    /// Saves this colour, or none.
    Colour(Uuid, Option<&'static str>),
    /// Opens the disc.
    Custom(Uuid),
}

/// One swatch: its colour (none draws the outlined No colour), ringed when chosen. A colour is
/// a radio; Custom colour opens a page, so it is a button named with its colour.
fn swatch(
    key: String,
    fill: Option<Color>,
    chosen: bool,
    name: &str,
    (pick, usable): (Pick, bool),
    look: &Look,
) -> El {
    let ring = if chosen {
        look.palette.text_primary
    } else {
        look.palette.line_subtle
    };
    let mut swatch = el()
        .key(key)
        .size(SWATCH_PT, SWATCH_PT)
        .radius(look.radius(SWATCH_RADIUS))
        .center()
        .border(SWATCH_RING_PT, ring)
        .label(name.to_owned());
    swatch = match pick {
        Pick::Colour(..) => swatch.role("radio").checked(chosen),
        Pick::Custom(_) => swatch.role("button"),
    };
    swatch = if usable {
        swatch
            .focusable(true)
            .focus_selected(chosen)
            .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
            .on_press_tx(move |shell: &mut Shell, tx| match pick {
                Pick::Colour(role, colour) => shell.role_colour_pick(role, colour),
                Pick::Custom(role) => shell.settings_page(PageId::ServerRoleColour(role), tx),
            })
    } else {
        swatch.disabled(true).opacity(BUTTON_DISABLED_OPACITY)
    };
    swatch = match (fill, pick) {
        (Some(fill), _) => swatch.fill(fill),
        (None, Pick::Colour(..)) => swatch
            .fill(look.palette.surface_tile)
            .child(icon(&MINUS, ROW_ICON_PT * 0.8).color(look.palette.text_muted)),
        (None, Pick::Custom(_)) => swatch
            .fill(look.palette.surface_tile)
            .child(icon(&PALETTE, ROW_ICON_PT * 0.8).color(look.palette.text_secondary)),
    };
    swatch
}

/// A role in the Roles list: its colour's dot and its count before ›, which opens it.
pub(super) fn role_item(
    line: El,
    spoken: &str,
    page: PageId,
    (colour, count): (Option<&str>, &str),
    look: &Look,
) -> El {
    super::controls::pressable(line, look)
        .role("link")
        .label(format!("{spoken}, {count}"))
        .on_press_tx(move |shell: &mut Shell, tx| shell.settings_page(page, tx))
        .child(role_dot(colour, look))
        .child(super::controls::value_text(count, look))
        .child(icon(&CHEVRON_RIGHT, ROW_ICON_PT).color(look.palette.text_muted))
}

/// A role's colour as a dot in the Roles list; an outline when it has none.
fn role_dot(colour: Option<&str>, look: &Look) -> El {
    let dot = el()
        .size(ROLE_DOT_PT, ROLE_DOT_PT)
        .radius(ROLE_DOT_PT / 2.0)
        .a11y_hidden();
    match colour
        .and_then(stored_colour)
        .as_deref()
        .and_then(rune::color::hex)
    {
        Some(fill) => dot.fill(fill),
        None => dot.border(FIELD_OUTLINE_PT, look.palette.line_strong),
    }
}

/// A role's dot in the Roles list, in points.
const ROLE_DOT_PT: f32 = 12.0;

#[cfg(test)]
mod tests {
    use super::{colour_name, disc_point, fitted, hex_of, stored_colour, typed_colour};
    use crate::design::BackgroundColour;

    #[test]
    fn a_typed_colour_is_stored_as_six_upper_case_digits() {
        assert_eq!(typed_colour("#0090ff").as_deref(), Some("#0090FF"));
        assert_eq!(typed_colour("e5484d").as_deref(), Some("#E5484D"));
        assert_eq!(typed_colour(" #f0a ").as_deref(), Some("#FF00AA"));
        assert_eq!(typed_colour("#12345"), None);
        assert_eq!(typed_colour("#GGGGGG"), None);
    }

    #[test]
    fn a_point_on_the_disc_comes_back_where_it_was_saved() {
        let point = BackgroundColour {
            hue_degrees: 250.0,
            vividness: 0.6,
        };
        let back = disc_point(&hex_of(point)).unwrap();
        assert!((back.hue_degrees - 250.0).abs() < 2.0, "{back:?}");
        assert!((back.vividness - 0.6).abs() < 0.05, "{back:?}");
    }

    #[test]
    fn a_colour_past_what_a_screen_shows_is_fitted_and_comes_back_where_it_was_saved() {
        // Cyan at full vividness is outside sRGB at the disc's lightness.
        let edge = BackgroundColour {
            hue_degrees: 195.0,
            vividness: 1.0,
        };
        let fit = fitted(edge);
        assert!(fit.vividness < 1.0, "{fit:?}");
        let back = disc_point(&hex_of(edge)).unwrap();
        assert!((back.hue_degrees - 195.0).abs() < 2.0, "{back:?}");
        assert!(
            (back.vividness - fit.vividness).abs() < 0.03,
            "{back:?} vs {fit:?}"
        );
    }

    #[test]
    fn only_six_hex_digits_from_a_server_are_a_colour() {
        assert_eq!(stored_colour("#0090ff").as_deref(), Some("#0090FF"));
        // Three bytes that aren't hex digits (one of them two bytes long) are no colour.
        assert_eq!(stored_colour("#éx"), None);
        assert_eq!(stored_colour("#abc"), None);
        assert_eq!(stored_colour("0090ff"), None);
        assert_eq!(disc_point("#éx"), None);
        assert_eq!(typed_colour("##abc"), None);
    }

    #[test]
    fn a_colour_has_the_palettes_name_or_its_digits() {
        assert_eq!(colour_name(Some("#0090ff")), "Blue");
        assert_eq!(colour_name(Some("#123abc")), "#123ABC");
        assert_eq!(colour_name(None), "No colour");
    }
}
