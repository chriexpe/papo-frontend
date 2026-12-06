//! The editor's foot note: what will be sent. A picture's size and format,
//! once edited its new size; a file's kind and size; a trimmed recording's
//! length before and after; a fixed use's saved size.

use super::Shown;
use crate::attaching::extension_label;
use crate::composer::tray::TileKind;
use crate::image_editor::state::Use;
use crate::image_editor::trim::format_time;
use crate::strings;

/// The foot's note: "3151 × 2102 · JPEG · 1.8 MB", once edited
/// "3151 × 2102 → 2102 × 2102 · JPEG"; for a fixed use, the size it is
/// saved at.
pub(super) fn note(shown: &Shown<'_>) -> String {
    let editor = shown.editor;
    // A video's kind and size, until its probe lands; then what its plan sends.
    if matches!(
        shown.kind,
        TileKind::File | TileKind::Video | TileKind::Audio
    ) {
        // What goes: its kind and size; a file is never re-encoded.
        let size = shown.size_bytes.map(strings::size).unwrap_or_default();
        let format = extension_label(shown.name);
        // A video's: the expected result's size, from the SDK's plan.
        if let (Some(video), Some(edit)) = (&editor.video, &editor.trim)
            && let Err(papo_sdk::ExportRefusal::NeedsLowerResolution { .. }) =
                super::video::plan_of(editor, edit, video)
            && let papo_sdk::SizeChoice::FitTo { max_bytes } = video.size_sent()
        {
            // Waiting for a consent: the most it may come to. Another refusal sends nothing,
            // so it states no size.
            return strings::editor_note_video(
                &format,
                &format_time(edit.trim.duration_us()),
                &format_time(edit.trim.kept_us()),
                &strings::size(max_bytes),
            );
        }
        if let (Some(video), Some(edit)) = (&editor.video, &editor.trim)
            && let Ok(plan) = super::video::plan_of(editor, edit, video)
            && (edit.trim.saved().is_some() || plan.expected.reencodes)
        {
            let kept = plan.expected.range.map_or(edit.trim.kept_us(), |range| {
                range.end_us.saturating_sub(range.start_us)
            });
            let (total, kept) = (format_time(edit.trim.duration_us()), format_time(kept));
            // An automatic size's is a bound, measured only once it ran.
            return if plan.compaction.is_some() {
                strings::editor_note_video_bound(&format, &total, &kept, plan.expected.bytes)
            } else {
                strings::editor_note_video(
                    &format,
                    &total,
                    &kept,
                    &strings::size(plan.expected.bytes),
                )
            };
        }
        return match editor
            .trim
            .as_ref()
            .filter(|edit| edit.trim.saved().is_some())
        {
            Some(edit) => {
                // About the kept share of the file, until the cut is written.
                let kept_bytes = shown.size_bytes.map(|bytes| {
                    let share = u128::from(edit.trim.kept_us()) * u128::from(bytes)
                        / u128::from(edit.trim.duration_us().max(1));
                    u64::try_from(share).unwrap_or(bytes)
                });
                strings::editor_note_trimmed(
                    &format,
                    &format_time(edit.trim.duration_us()),
                    &format_time(edit.trim.kept_us()),
                    &kept_bytes.map(strings::size).unwrap_or_default(),
                )
            }
            None => strings::editor_note_file(&format, &size),
        };
    }
    let Some(facts) = &editor.facts else {
        return String::new();
    };
    match editor.use_ {
        Use::Avatar | Use::ServerImage | Use::WebhookImage => strings::editor_note_fixed(512, 512),
        Use::Emoji => strings::editor_note_fixed(320, 320),
        Use::Banner => strings::editor_note_fixed(1500, 500),
        Use::Attachment => {
            let size = strings::size(facts.size_bytes);
            match editor.crop.as_ref().filter(|crop| !crop.untouched()) {
                Some(crop) => {
                    let (cw, ch) = crop.rect().map_or_else(
                        || {
                            if crop.turns % 2 == 1 {
                                (facts.height, facts.width)
                            } else {
                                (facts.width, facts.height)
                            }
                        },
                        |rect| (rect.width, rect.height),
                    );
                    strings::editor_note_edited(facts.width, facts.height, cw, ch, facts.format)
                }
                None => strings::editor_note(facts.width, facts.height, facts.format, &size),
            }
        }
    }
}
