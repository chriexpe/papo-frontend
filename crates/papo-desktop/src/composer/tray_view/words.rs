//! What a tray tile says: its size line (a trimmed recording's kept length
//! and size) and what assistive technology hears for it.

use crate::composer::tray::{Preparation, Tile, TileKind};
use crate::image_editor::trim::format_time;
use crate::strings;

/// A file tile's line: its size, or for a trimmed recording the kept length
/// and the prepared file's size ("0:06.6 · 27 KB").
pub(super) fn size_words(tile: &Tile) -> String {
    let prepared_bytes = match tile.preparation() {
        Some(Preparation::Ready(staged)) => Some(staged.size_bytes()),
        _ => None,
    };
    let size = prepared_bytes
        .or(tile.size_bytes)
        .map(strings::size)
        .unwrap_or_default();
    match tile.edit.trim {
        Some(kept) => {
            let snapped = tile
                .trimming()
                .and_then(|grid| grid.snap(kept))
                .unwrap_or(kept);
            let kept_us = snapped.end_us.saturating_sub(snapped.start_us);
            strings::tray_trimmed_line(&format_time(kept_us), &size)
        }
        None => size,
    }
}

/// What assistive technology hears for a tile: "Image, praia.jpg, 2.4 MB",
/// or "Preparing praia.jpg" while it copies.
pub(super) fn spoken(tile: &Tile) -> String {
    if tile.busy() {
        return strings::tray_preparing(&tile.name);
    }
    if let Some(Preparation::Failed(_)) = tile.preparation() {
        return strings::tray_failed(&tile.name);
    }
    let size = size_words(tile);
    let mut spoken = match tile.kind {
        TileKind::Image => strings::tray_tile_image(&tile.name, &size),
        TileKind::Gif => strings::tray_tile_gif(&tile.name, &size),
        TileKind::Video => strings::tray_tile_video(&tile.name, &size),
        TileKind::Audio | TileKind::File => strings::tray_tile_file(&tile.name, &size),
    };
    for (on, mark) in [
        (tile.edit.trim.is_some(), strings::tray_trimmed()),
        (tile.anonymized(), strings::tray_anonymous()),
        (tile.renamed(), strings::tray_renamed()),
    ] {
        if on {
            spoken.push_str(", ");
            spoken.push_str(mark);
        }
    }
    spoken
}
