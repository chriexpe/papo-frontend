//! The strings of a video's trim and size in the editor and the tray (`docs/design.md` §14.10,
//! the video editor; `Papo-D7d-mock.html`): how the cut lands, Size and its choices, what the
//! plan expects or why it can't, and the tiles' prepared, failed and oversized states. The
//! catalog entries are `editor.cut_*`, `editor.size*`, `editor.fit_*`, `editor.estimate*`,
//! `editor.cant_*` and the D7d `tray.*` ones.

use papo_sdk::MAX_ATTACHMENT_BYTES;

use super::{I18N, Key, catalog, size};

/// A lossless cut's line: "Lossless cut · 0:01.63 – 0:05.50".
pub(crate) fn editor_cut_lossless(start: &str, end: &str) -> String {
    template!("editor.cut_lossless", "start" => start, "end" => end)
}

/// Why a lossless cut starts before the handle.
pub(crate) fn editor_cut_lossless_why() -> &'static str {
    text!("editor.cut_lossless_why")
}

/// The "Cut exactly here" switch and its line.
pub(crate) fn editor_cut_exact_switch() -> &'static str {
    text!("editor.cut_exact_switch")
}

pub(crate) fn editor_cut_exact_sub() -> &'static str {
    text!("editor.cut_exact_sub")
}

/// An exact cut's line, alone or with a size.
pub(crate) fn editor_cut_exact() -> &'static str {
    text!("editor.cut_exact")
}

pub(crate) fn editor_cut_exact_with_size() -> &'static str {
    text!("editor.cut_exact_with_size")
}

/// The Size row and its choices.
pub(crate) fn editor_size() -> &'static str {
    text!("editor.size")
}

pub(crate) fn editor_size_original() -> &'static str {
    text!("editor.size_original")
}

pub(crate) fn editor_size_original_sub() -> &'static str {
    text!("editor.size_original_sub")
}

pub(crate) fn editor_size_fit() -> &'static str {
    text!("editor.size_fit")
}

pub(crate) fn editor_size_fit_sub() -> &'static str {
    text!("editor.size_fit_sub")
}

/// A Fit ceiling: "Up to 25 MB".
pub(crate) fn editor_fit_up_to(bytes: u64) -> String {
    template!("editor.fit_up_to", "size" => size(bytes))
}

/// What the plan expects: "About 24 MB, from 61 MB", or "61 MB, as it is".
pub(crate) fn editor_estimate(bytes: u64, original: u64) -> String {
    template!("editor.estimate", "size" => size(bytes), "original" => size(original))
}

/// Why a tile's automatic size went without compacting.
pub(crate) fn tray_not_compacted(reason: papo_sdk::video_plan::NotCompacted) -> &'static str {
    use papo_sdk::video_plan::NotCompacted;
    match reason {
        NotCompacted::AlreadyLean => text!("tray.not_compacted_lean"),
        NotCompacted::CantKeep => text!("tray.not_compacted_cant"),
        NotCompacted::Unavailable => text!("tray.not_compacted_unavailable"),
        NotCompacted::Failed => text!("tray.not_compacted_failed"),
        _ => text!("tray.not_compacted"),
    }
}

/// Automatic in the editor's Size: what it does.
pub(crate) fn editor_size_automatic() -> &'static str {
    text!("editor.size_automatic")
}

/// Automatic's line in the Size dropdown.
pub(crate) fn editor_size_automatic_sub() -> &'static str {
    text!("editor.size_automatic_sub")
}

/// Automatic's estimate: at most the part's own bytes, smaller if compacting is kept.
pub(crate) fn editor_estimate_automatic(bytes: u64) -> String {
    template!("editor.estimate_automatic", "size" => size(bytes))
}

/// Automatic on a part over what the message has left (`room`): compacted to fit, if it can.
pub(crate) fn editor_estimate_automatic_fit(room: u64) -> String {
    template!("editor.estimate_automatic_fit", "size" => size(room))
}

/// A smaller file's plan: at `rate` fps (when lowered), then quality and resolution, under
/// `room`.
pub(crate) fn editor_estimate_smaller(rate: Option<String>, room: u64) -> String {
    if let Some(rate) = rate {
        template!("editor.estimate_smaller_rate", "rate" => rate, "size" => size(room))
    } else {
        template!("editor.estimate_smaller", "size" => size(room))
    }
}

/// Compact, smaller file in the editor's Size.
pub(crate) fn editor_size_smaller() -> &'static str {
    text!("editor.size_smaller")
}

/// Compact, smaller file's line in the Size dropdown.
pub(crate) fn editor_size_smaller_sub() -> &'static str {
    text!("editor.size_smaller_sub")
}

/// Fit to size's frame-rate switch.
pub(crate) fn editor_fit_frame_rate() -> &'static str {
    text!("editor.fit_frame_rate")
}

/// Its line: what it does.
pub(crate) fn editor_fit_frame_rate_sub() -> &'static str {
    text!("editor.fit_frame_rate_sub")
}

/// Automatic, from the standing preference, on a video already lean for what it shows.
pub(crate) fn editor_automatic_efficient() -> &'static str {
    text!("editor.automatic_efficient")
}

/// Automatic on a video it can't compact faithfully.
pub(crate) fn editor_automatic_kept() -> &'static str {
    text!("editor.automatic_kept")
}

/// An estimate past what the message has left (`room`), and how to bring it under.
pub(crate) fn editor_estimate_over(bytes: u64, room: u64) -> String {
    template!("editor.estimate_over", "size" => size(bytes), "room" => size(room))
}

pub(crate) fn editor_estimate_original(bytes: u64) -> String {
    template!("editor.estimate_original", "size" => size(bytes))
}

/// A size that needs a lower resolution, and the switch that agrees to it.
pub(crate) fn editor_fit_tradeoff(bytes: u64, from: u32) -> String {
    let from = from.to_string();
    template!("editor.fit_tradeoff", "size" => size(bytes), "from" => from)
}

pub(crate) fn editor_fit_lower(to: u32) -> String {
    let to = to.to_string();
    template!("editor.fit_lower", "to" => to)
}

/// A size that can't hold this length at any resolution.
pub(crate) fn editor_fit_impossible() -> &'static str {
    text!("editor.fit_impossible")
}

/// Why this video can't be re-encoded (or copied), when a choice needs it.
pub(crate) fn editor_cant_reencode_depth() -> &'static str {
    text!("editor.cant_reencode_depth")
}

pub(crate) fn editor_cant_reencode_chroma() -> &'static str {
    text!("editor.cant_reencode_chroma")
}

pub(crate) fn editor_cant_reencode_tracks() -> &'static str {
    text!("editor.cant_reencode_tracks")
}

pub(crate) fn editor_cant_copy() -> &'static str {
    text!("editor.cant_copy")
}

/// A video's foot note: "MP4 · 1:08.0 → 0:31.4 · About 24 MB".
/// A video's foot note under an automatic size: at most `bytes`, known once compacted.
pub(crate) fn editor_note_video_bound(format: &str, total: &str, kept: &str, bytes: u64) -> String {
    template!(
        "editor.note_video_bound",
        "format" => format,
        "total" => total,
        "kept" => kept,
        "size" => size(bytes)
    )
}

pub(crate) fn editor_note_video(format: &str, total: &str, kept: &str, size: &str) -> String {
    template!(
        "editor.note_video",
        "format" => format,
        "total" => total,
        "kept" => kept,
        "size" => size
    )
}

/// A tile's mark for a video made smaller, as assistive technology hears it.
pub(crate) fn tray_compacted() -> &'static str {
    text!("tray.compacted")
}

/// A prepared tile's tip: "clip.mp4 · 29 MB (was 61 MB)".
pub(crate) fn tray_prepared_tip(name: &str, bytes: u64, original: u64) -> String {
    template!(
        "tray.prepared_tip",
        "name" => name,
        "size" => size(bytes),
        "original" => size(original)
    )
}

/// A failed tile's menu items.
pub(crate) fn tray_retry() -> &'static str {
    text!("tray.retry")
}

pub(crate) fn tray_use_original() -> &'static str {
    text!("tray.use_original")
}

/// Why a preparation failed with its result over the limit.
pub(crate) fn tray_too_big_result(limit: u64) -> String {
    template!("tray.too_big_result", "limit" => size(limit))
}

/// An oversized video's banner on its tile: "Over 100 MB: trim or fit".
pub(crate) fn tray_oversized() -> String {
    template!("tray.oversized", "limit" => size(MAX_ATTACHMENT_BYTES))
}

/// The notice at Send while an oversized video has no edit: "trip.mov is 640 MB. Open it to
/// trim it or fit it under 100 MB."
pub(crate) fn tray_oversized_tip(name: &str, bytes: u64) -> String {
    template!(
        "tray.oversized_tip",
        "name" => name,
        "size" => size(bytes),
        "limit" => size(MAX_ATTACHMENT_BYTES)
    )
}
