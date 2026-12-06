//! A video's choices in the editor (`docs/design.md` §14.10, the video editor;
//! `Papo-D7d-mock.html`): how its trim cuts (on a keyframe, or exactly), its Size (Original or
//! Fit to size, with the ceiling chosen and the resolution agreed to), and what the SDK's plan
//! says of them now — the part really sent, about how large, or why it can't be.
//!
//! Pure: the plan is the SDK's (`papo_sdk::video_plan::plan`), the same one Save's preparation
//! runs, so what the editor shows is what is sent. The timeline (handles, playhead, fields) is
//! `trim`'s, on a grid of the video's frames.

use papo_sdk::{
    Anonymize, AttachmentEdit, ExportCapabilities, ExportPlan, ExportRefusal, FrameRateChoice,
    MAX_ATTACHMENT_BYTES, MediaFacts, SizeChoice, TrimCut, TrimGrid, TrimRange, video_plan,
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
    /// Fit to size's frame rate: the source's, or at most 30.
    pub(crate) frame_rate: FrameRateChoice,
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
            frame_rate: edit.frame_rate,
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
        if self.size == size {
            return;
        }
        self.size = size;
        // A ceiling changed: an earlier consent to a resolution is for another size.
        self.allow_height = None;
    }

    /// Whether Fit to size can be offered: this device re-encodes and the message has room.
    pub(crate) fn offers_fit(&self) -> bool {
        self.offers_size() && self.room_bytes > 0
    }

    /// The size Save sends: Fit's ceiling held to what the message has left, an automatic
    /// size given it.
    pub(crate) fn size_sent(&self) -> SizeChoice {
        match self.size {
            SizeChoice::FitTo { max_bytes } => SizeChoice::FitTo {
                max_bytes: max_bytes.min(self.room_bytes),
            },
            SizeChoice::Automatic { only_if_large, .. } => SizeChoice::Automatic {
                only_if_large,
                max_bytes: self.room_bytes,
            },
            SizeChoice::Smaller { .. } => SizeChoice::Smaller {
                max_bytes: self.room_bytes,
            },
            other => other,
        }
    }

    /// The frame rate Save sends: Fit's choice; an automatic size or Original keep the
    /// source's (a smaller file lowers it itself).
    pub(crate) fn frame_rate_sent(&self) -> FrameRateChoice {
        match self.size {
            SizeChoice::FitTo { .. } => self.frame_rate,
            _ => FrameRateChoice::Source,
        }
    }

    /// The lower frame rate Fit can offer for this video ("At most 30 fps"), when it is above.
    pub(crate) fn lower_frame_rate(&self) -> Option<papo_sdk::FrameRate> {
        video_plan::frame_rate_cap(&self.facts).map(|cap| cap.rate)
    }

    /// The edit these choices make with `trim` and `anonymize`, the ceiling held to the room.
    pub(crate) fn edit(&self, trim: Option<TrimRange>, anonymize: Anonymize) -> AttachmentEdit {
        AttachmentEdit {
            anonymize,
            trim,
            cut: self.cut,
            size: self.size_sent(),
            allow_height: self.allow_height,
            frame_rate: self.frame_rate_sent(),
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

    /// The SDK's plan for `trim` without a size: where the cut lands as it is, which an
    /// automatic size falls back to when compacting isn't kept.
    pub(crate) fn cut_plan(
        &self,
        trim: Option<TrimRange>,
        anonymize: Anonymize,
    ) -> Result<ExportPlan, ExportRefusal> {
        let as_it_is = AttachmentEdit {
            size: SizeChoice::Original,
            ..self.edit(trim, anonymize)
        };
        video_plan::plan(&self.facts, &as_it_is, self.capabilities)
    }

    /// Whether "Cut exactly here" is offered for `trim`: chosen already, or this device
    /// re-encodes and a lossless cut can't start where asked (it starts on an earlier keyframe,
    /// or the source can't be copied at all).
    pub(crate) fn offers_exact(&self, trim: Option<TrimRange>, anonymize: Anonymize) -> bool {
        if self.cut == TrimCut::Exact {
            return true;
        }
        if !self.capabilities.encode || trim.is_none() {
            return false;
        }
        match self.cut_plan(trim, anonymize) {
            Ok(plan) => {
                plan.expected.range.map(|range| range.start_us) != trim.map(|range| range.start_us)
            }
            Err(refusal) => refusal == ExportRefusal::CannotCopy,
        }
    }
}

#[cfg(test)]
mod tests {
    //! The choices the editor offers for a video, against the SDK's own plan.

    use super::*;
    use papo_sdk::{AudioCoding, AudioFacts, FrameRate, ProbedContainer, VideoCoding, VideoFacts};
    use std::sync::Arc;

    /// Ten seconds of 1080p at 30 fps, 40 MB, a keyframe every two seconds.
    fn facts(keyframes_us: &[u64]) -> MediaFacts {
        let mut facts = MediaFacts::new(ProbedContainer::Mp4, 10_000_000, 40 << 20);
        let mut video = VideoFacts::new(VideoCoding::H264, 1920, 1080);
        video.frame_rate = FrameRate::new(30, 1);
        facts.video = Some(video);
        facts.audio = vec![AudioFacts::new(AudioCoding::Aac, 2, 48_000)];
        facts.keyframes_us = Arc::from(keyframes_us);
        facts
    }

    fn choices(keyframes_us: &[u64], room_bytes: u64) -> VideoChoices {
        VideoChoices::new(
            facts(keyframes_us),
            ExportCapabilities::new(true, true),
            &AttachmentEdit::default(),
            room_bytes,
        )
    }

    fn range(start_us: u64, end_us: u64) -> TrimRange {
        TrimRange { start_us, end_us }
    }

    const GOP: [u64; 5] = [0, 2_000_000, 4_000_000, 6_000_000, 8_000_000];

    #[test]
    fn cut_exactly_is_offered_only_where_a_copy_cant_start_as_asked() {
        let video = choices(&GOP, 100 << 20);
        assert!(!video.offers_exact(Some(range(4_000_000, 9_000_000)), Anonymize::Off));
        assert!(video.offers_exact(Some(range(4_300_000, 9_000_000)), Anonymize::Off));
        // A source whose shown part starts past its first keyframe can't be copied from 0.
        let hidden = choices(&[1_800_000, 3_800_000], 100 << 20);
        assert!(hidden.offers_exact(Some(range(0, 3_000_000)), Anonymize::Off));
    }

    #[test]
    fn picking_fit_again_keeps_the_resolution_agreed_to() {
        let mut video = choices(&GOP, 100 << 20);
        video.choose_size(SizeChoice::FitTo {
            max_bytes: 10 << 20,
        });
        video.allow_height = Some(720);
        video.choose_size(SizeChoice::FitTo {
            max_bytes: 10 << 20,
        });
        assert_eq!(video.allow_height, Some(720));
        video.choose_size(SizeChoice::FitTo {
            max_bytes: 25 << 20,
        });
        assert_eq!(video.allow_height, None, "another ceiling asks again");
    }

    #[test]
    fn fit_is_held_to_the_room_and_not_offered_without_any() {
        let video = choices(&GOP, 30 << 20);
        assert_eq!(video.fit_choices(), [10 << 20, 25 << 20]);
        let mut tight = choices(&GOP, 3 << 20);
        assert_eq!(tight.fit_choices(), [3 << 20]);
        tight.choose_size(SizeChoice::FitTo {
            max_bytes: 10 << 20,
        });
        assert_eq!(tight.size_sent(), SizeChoice::FitTo { max_bytes: 3 << 20 });
        assert!(!choices(&GOP, 0).offers_fit());
    }

    #[test]
    fn an_automatic_size_falls_back_to_the_cut_it_would_have_without() {
        let mut video = choices(&GOP, 100 << 20);
        video.choose_size(SizeChoice::Automatic {
            only_if_large: false,
            max_bytes: 100 << 20,
        });
        let off_keyframe = Some(range(4_300_000, 9_000_000));
        let plan = video.plan(off_keyframe, Anonymize::Off).unwrap();
        assert!(plan.compaction.is_some(), "picked by hand, it is tried");
        let cut = video.cut_plan(off_keyframe, Anonymize::Off).unwrap();
        assert_eq!(
            cut.expected.range.map(|kept| kept.start_us),
            Some(4_000_000)
        );
        assert!(video.offers_exact(off_keyframe, Anonymize::Off));
    }
}
