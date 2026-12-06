//! A video's choices in the editor (`docs/design.md` §14.10, the video editor;
//! `Papo-D7d-mock.html`): how its trim cuts (on a keyframe, or exactly), its Size (Original or
//! Fit to size, with the ceiling chosen and the resolution agreed to), and what the SDK's plan
//! says of them now — the part really sent, about how large, or why it can't be.
//!
//! Pure: the plan is the SDK's (`papo_sdk::video_plan::plan`), the same one Save's preparation
//! runs, so what the editor shows is what is sent. The timeline (handles, playhead, fields) is
//! `trim`'s, on a grid of the video's frames.

use papo_sdk::{
    Anonymize, AttachmentEdit, ExportCapabilities, ExportPlan, ExportRefusal, MAX_ATTACHMENT_BYTES,
    MediaFacts, SizeChoice, TrimCut, TrimGrid, TrimRange, video_plan,
};

/// The ceilings Fit to size offers, in bytes: 10, 25, 50 and 100 MB (binary, as shown).
pub(crate) const FIT_CHOICES: [u64; 4] = [10 << 20, 25 << 20, 50 << 20, 100 << 20];

/// A frame's length when the video states no rate, in microseconds (30 frames a second).
const DEFAULT_FRAME_US: u64 = 33_333;

/// One video's choices while the editor is open.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct VideoChoices {
    pub(crate) facts: MediaFacts,
    pub(crate) capabilities: ExportCapabilities,
    /// "Cut exactly here".
    pub(crate) cut: TrimCut,
    /// Original, or Fit to size with the ceiling chosen (before the message's room).
    pub(crate) size: SizeChoice,
    /// The shorter side agreed to, when a size needs a lower one.
    pub(crate) allow_height: Option<u32>,
    /// What the message has left for this file, in bytes.
    pub(crate) room_bytes: u64,
}

impl VideoChoices {
    /// The choices a tile's `edit` holds, for a video of `facts`, with `room_bytes` left in its
    /// message.
    pub(crate) fn new(
        facts: MediaFacts,
        capabilities: ExportCapabilities,
        edit: &AttachmentEdit,
        room_bytes: u64,
    ) -> Self {
        Self {
            facts,
            capabilities,
            cut: edit.cut,
            size: edit.size,
            allow_height: edit.allow_height,
            room_bytes: room_bytes.min(MAX_ATTACHMENT_BYTES),
        }
    }

    /// The grid the handles snap to: one frame, at the video's average rate.
    pub(crate) fn grid(&self) -> Option<TrimGrid> {
        let frame_us = self
            .facts
            .video
            .and_then(|video| video.frame_rate)
            .map_or(DEFAULT_FRAME_US, |rate| {
                1_000_000 * u64::from(rate.denominator) / u64::from(rate.numerator)
            })
            .clamp(1_000, 1_000_000);
        TrimGrid::new(
            1_000_000,
            self.facts.duration_us,
            u32::try_from(frame_us).unwrap_or(33_333),
            0,
        )
    }

    /// Whether Size is offered: only where this device can re-encode.
    pub(crate) fn offers_size(&self) -> bool {
        self.capabilities.encode
    }

    /// The ceilings Fit offers: the standard ones up to what the message has left, or just that
    /// when it is less than the smallest.
    pub(crate) fn fit_choices(&self) -> Vec<u64> {
        let fitting: Vec<u64> = FIT_CHOICES
            .iter()
            .copied()
            .filter(|bytes| *bytes <= self.room_bytes)
            .collect();
        if fitting.is_empty() && self.room_bytes > 0 {
            vec![self.room_bytes]
        } else {
            fitting
        }
    }

    /// Fit to size with `max_bytes`, or Original.
    pub(crate) fn choose_size(&mut self, size: SizeChoice) {
        self.size = size;
        // A ceiling changed: an earlier consent to a resolution is for another size.
        self.allow_height = None;
    }

    /// The size Save sends: Fit's ceiling held to what the message has left.
    pub(crate) fn size_sent(&self) -> SizeChoice {
        match self.size {
            SizeChoice::FitTo { max_bytes } => SizeChoice::FitTo {
                max_bytes: max_bytes.min(self.room_bytes),
            },
            other => other,
        }
    }

    /// The edit these choices make with `trim` and `anonymize`, the ceiling held to the room.
    pub(crate) fn edit(&self, trim: Option<TrimRange>, anonymize: Anonymize) -> AttachmentEdit {
        AttachmentEdit {
            anonymize,
            trim,
            cut: self.cut,
            size: self.size_sent(),
            allow_height: self.allow_height,
            ..AttachmentEdit::default()
        }
    }

    /// The SDK's plan for `trim` now.
    pub(crate) fn plan(
        &self,
        trim: Option<TrimRange>,
        anonymize: Anonymize,
    ) -> Result<ExportPlan, ExportRefusal> {
        video_plan::plan(&self.facts, &self.edit(trim, anonymize), self.capabilities)
    }

    /// Whether `start_us` is on a keyframe: a lossless cut starts exactly there.
    pub(crate) fn on_keyframe(&self, start_us: u64) -> bool {
        start_us == 0 || self.facts.keyframes_us.binary_search(&start_us).is_ok()
    }
}
