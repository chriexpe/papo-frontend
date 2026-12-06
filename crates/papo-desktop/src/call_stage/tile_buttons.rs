//! A call tile's buttons (`docs/design.md` §17.2, §17.7): at its top right on dark glass, shown
//! while the pointer or the keyboard is on the tile.
//!
//! Owns the buttons; the tile is `tiles`'.

use rune::{El, el, icon, row};

use super::tiles::Tile;
use crate::call_layouts::LayoutSurface;
use crate::design::{
    TILE_BUTTON_GAP_PT, TILE_BUTTON_ICON_PT, TILE_BUTTON_PT, TILE_CHIP_INSET_PT, TileInk,
};
use crate::icons::{CHEVRON_DOWN, FULLSCREEN, GRID, MORE, SPOTLIGHT};
use crate::message_media::video_bar::tint;
use crate::shell::Shell;
use crate::strings;

/// The tile's buttons at its top right, shown while the pointer or the keyboard is on it: Full
/// screen (the call viewer; in it, this tile alone), Spotlight (Show everyone on the spotlit
/// tile; not in the viewer), ⌄ (every layout, for this tile), then More, the person's menu (not
/// on yours, nor in the viewer).
pub(super) fn buttons(
    drawn: &Tile<'_>,
    element_key: &str,
    name: &str,
    in_viewer: bool,
    ink: &TileInk,
) -> El {
    let key = drawn.key;
    let from = element_key.to_owned();
    let full_screen = tile_button(
        format!("{element_key}-full-screen"),
        &FULLSCREEN,
        &strings::call_full_screen_of(name),
        ink,
    )
    .on_press_tx(move |shell: &mut Shell, tx| {
        shell.call_full_screen_pressed(key, from.clone(), tx);
    });
    let spotlight = (!in_viewer).then(|| {
        let (mark, words) = if drawn.spotlit {
            (&GRID, strings::call_show_everyone().to_owned())
        } else {
            (&SPOTLIGHT, strings::call_spotlight(name))
        };
        tile_button(format!("{element_key}-spotlight"), mark, &words, ink)
            .on_press(move |shell: &mut Shell| shell.call_tile_pressed(key))
    });
    // Every layout, for this tile: Spotlight it with people beside or below, or the Grid.
    let surface = if in_viewer {
        LayoutSurface::Viewer
    } else {
        LayoutSurface::Stage
    };
    let layouts_key = format!("{element_key}-layouts");
    let trigger = layouts_key.clone();
    let layouts = tile_button(
        layouts_key,
        &CHEVRON_DOWN,
        &strings::call_layouts_of(name),
        ink,
    )
    .on_press_tx(move |shell: &mut Shell, tx| {
        shell.open_call_layout(surface, Some(key), trigger.clone(), tx);
    });
    let more = (!drawn.person.you && !in_viewer).then(|| {
        let more_key = format!("{element_key}-more");
        let anchor = more_key.clone();
        tile_button(more_key, &MORE, &strings::call_person_menu(name), ink).on_press_tx(
            move |shell: &mut Shell, tx| shell.call_tile_person_pressed(key, anchor.clone(), tx),
        )
    });
    row()
        .pin(
            None,
            Some(TILE_CHIP_INSET_PT),
            Some(TILE_CHIP_INSET_PT),
            None,
        )
        .gap(TILE_BUTTON_GAP_PT)
        .group_opacity(0.0, 1.0)
        .child(full_screen)
        .children(spotlight)
        .child(layouts)
        .children(more)
}

/// A 28 pt dark button with `mark`, named `words` (tinted, not glass: it fades with the pointer).
fn tile_button(key: String, mark: &'static rune::Icon, words: &str, ink: &TileInk) -> El {
    tint(
        el().key(key)
            .size(TILE_BUTTON_PT, TILE_BUTTON_PT)
            .radius(TILE_BUTTON_PT / 4.0)
            .center()
            .role("button")
            .label(words)
            .focusable(true)
            .press_on_return()
            .child(
                icon(mark, TILE_BUTTON_ICON_PT)
                    .color(ink.chip_ink)
                    .a11y_hidden(),
            ),
    )
}
