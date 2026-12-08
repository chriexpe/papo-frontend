//! Where a finished voice recording lands, and what the notice says of how a recording ended
//! or why it didn't start (`docs/design.md` §14.11). The recording itself is `recording.rs`'s.
//!
//! A recording joins the tray of the conversation it started in, by its key, as a staged file
//! does, if that tray still has room; the notice says why it ended early, or where it went when
//! that conversation isn't shown.

use papo_sdk::{AttachmentEdit, RecordingEnd, RecordingError, RecordingFailure};
use rune::Tx;

use super::Shell;
use super::staged_files::StagedRead;
use crate::attaching::{self, Offered, Refused};
use crate::composer::attached::Closed;
use crate::composer::tray::{Inspection, Tile, TileKind, TileSource};
use crate::notice::Refusal;
use crate::strings;
use crate::timeline::TimelineKey;

/// A finished recording, as it joins its conversation's tray.
pub(super) struct Landed {
    pub(super) name: String,
    pub(super) size_bytes: u64,
    pub(super) source: TileSource,
    pub(super) ended: RecordingEnd,
}

impl Shell {
    /// A finished recording joins `key`'s tray, as a staged file does, if the tray still has
    /// room; the notice says why it ended early, or where it went if not shown.
    pub(super) fn recording_landed(
        &mut self,
        key: TimelineKey,
        place: &str,
        budget_bytes: u64,
        landed: Landed,
        tx: &mut Tx,
    ) {
        let (held, held_bytes) = self.composer.tray_load(key);
        let offered = [Offered::File {
            name: landed.name.clone(),
            size_bytes: landed.size_bytes,
            editable_video: false,
        }];
        let plan = attaching::plan(&offered, held, held_bytes);
        if plan.taken.is_empty() {
            // Files attached while it recorded filled the message.
            let refused = plan.refused.unwrap_or(Refused::TooMany);
            return self.refuse(Refusal::Attach(refused), tx);
        }
        let tile = Tile {
            id: self.composer.next_tile_id(),
            name: landed.name,
            size_bytes: Some(landed.size_bytes),
            kind: TileKind::Audio,
            source: landed.source,
            thumbnail: None,
            video: None,
            // The recorder's own Ogg Opus, which the SDK cleans: Anonymize is offered in the
            // editor (its comment header names the encoder). Its grid comes with the
            // inspection read below.
            inspection: Inspection::CleanableMedia { trimming: None },
            // Sent as it was recorded unless edited: its `audio_` name is what makes the other
            // clients draw it as audio (B-029).
            edit: AttachmentEdit::default(),
            spoiler: false,
            typed_name: None,
            prepared: None,
        };
        let id = tile.id;
        match self.composer.attach(key, vec![tile]) {
            Ok(effects) => {
                self.run_composer(effects, Some(tx));
                // Its length and where it can be cut, for the editor.
                let read = self.composer.tile(key, id).and_then(StagedRead::of);
                self.read_staged_tiles(key, read.into_iter().collect());
            }
            Err(Closed::Editing | Closed::NoDraft | Closed::Recording) => {
                return self.refuse(Refusal::Recording(strings::record_lost().into()), tx);
            }
        }
        let shown_here = self.composer.shown().is_some_and(|(shown, _)| shown == key);
        let words = match landed.ended {
            RecordingEnd::LimitReached => Some(strings::record_limit(&strings::size(budget_bytes))),
            RecordingEnd::MicrophoneTaken => Some(strings::record_call_took().to_owned()),
            _ if !shown_here => Some(strings::record_kept_in(place)),
            _ => None,
        };
        if let Some(words) = words {
            self.refuse(Refusal::Recording(words), tx);
        }
    }
}

/// What the notice says of a start the SDK refused; none for one that needs no word.
pub(super) fn refusal_words(error: &RecordingError) -> Option<&'static str> {
    match error {
        RecordingError::InCall => Some(strings::record_in_call()),
        RecordingError::Unavailable => Some(strings::record_unsupported()),
        RecordingError::AlreadyRecording => Some(strings::record_still_finishing()),
        // The account closing: nothing to say.
        _ => None,
    }
}

pub(super) fn failure_words(failure: RecordingFailure) -> &'static str {
    match failure {
        RecordingFailure::MicrophoneUnavailable => strings::record_no_microphone(),
        RecordingFailure::MicrophoneBusy => strings::record_microphone_busy(),
        RecordingFailure::DeviceFailed => strings::record_device_failed(),
        RecordingFailure::Unsupported => strings::record_unsupported(),
        _ => strings::record_lost(),
    }
}
