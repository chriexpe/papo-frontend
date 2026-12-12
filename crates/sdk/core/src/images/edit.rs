//! The edit a client records on one attachment, and the fixed-size targets of uploads that
//! always re-encode.

use crate::TrimRange;
use serde::{Deserialize, Serialize};

/// A rectangle of pixels, `x` and `y` from the top-left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CropRect {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width; never zero.
    pub width: u32,
    /// Height; never zero.
    pub height: u32,
}

/// What the sender chose for one attachment, applied when the message is enqueued; until then the
/// original bytes stay staged unchanged, so an edit can be changed or undone.
///
/// The default changes nothing: the bytes go as staged, byte for byte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentEdit {
    /// Whether to send only what shows the picture or plays the sound (see the image path's and
    /// `av_containers`' keep-lists), under a random name.
    pub anonymize: Anonymize,
    /// Send under a random 15-character name (extension kept), whatever the file is. The bytes
    /// are not touched; anonymizing implies it.
    #[serde(default)]
    pub random_name: bool,
    /// The attachment's file name is already a random name the caller drew with
    /// [`random_attachment_name`](crate::random_attachment_name) and showed, so what the sender
    /// saw is what goes: Random name and anonymizing keep it rather than draw another. A name
    /// without that shape (15 lowercase letters and digits, then the extension) is not trusted
    /// and a new one is drawn, as without this flag. Alone it changes nothing.
    #[serde(default)]
    pub random_name_chosen: bool,
    /// Clockwise quarter turns (0 to 3) applied after the image's own orientation.
    pub quarter_turns: u8,
    /// The part kept, in the picture as it looks after orientation and `quarter_turns`.
    pub crop: Option<CropRect>,
    /// The part of an audio or video file kept, as asked, on the source's own timeline. Audio
    /// is cut between its codec frames ([`TrimGrid::snap`](crate::TrimGrid::snap)); a video
    /// without re-encoding starts at the keyframe at or before `start_us`, and exactly at it
    /// with [`TrimCut::Exact`] or a [`SizeChoice`] that re-encodes. The file's own metadata is
    /// kept unless anonymizing. A file the SDK cannot cut is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim: Option<TrimRange>,
    /// How a video's trim may cut: on keyframes without re-encoding (the default), or exactly,
    /// which re-encodes the video once. Audio is always cut on its codec frames.
    #[serde(default, skip_serializing_if = "TrimCut::is_lossless")]
    pub cut: TrimCut,
    /// How large a video may come out: as it is (the default), or re-encoded under a ceiling.
    #[serde(default, skip_serializing_if = "SizeChoice::is_original")]
    pub size: SizeChoice,
    /// The shorter side, in pixels, the sender agreed to send a video at when its size cannot
    /// be met at its own resolution ([`crate::ExportRefusal::NeedsLowerResolution`]); `None`
    /// keeps the source's. Never more than the source's, and never applied without a size that
    /// needs it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_height: Option<u32>,
    /// A re-encoded video's frame rate: the source's (the default), or at most 30 frames a
    /// second in the source's own cadence (60 → 30, 59.94 → 29.97, 50 → 25), frames dropped and
    /// never duplicated, its timing and length kept. A copy keeps every frame; with this a size
    /// is never met by a copy.
    #[serde(default, skip_serializing_if = "FrameRateChoice::is_source")]
    pub frame_rate: FrameRateChoice,
}

/// A re-encoded video's frame rate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum FrameRateChoice {
    /// As the source has it.
    #[default]
    Source,
    /// At most 30 frames a second, in the source's own cadence.
    AtMost30,
}

impl FrameRateChoice {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if passes a reference"
    )]
    const fn is_source(&self) -> bool {
        matches!(self, Self::Source)
    }
}

/// How a video's trim may cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum TrimCut {
    /// No re-encoding: the kept part starts at the keyframe at or before the requested start
    /// (the effective start a client shows), and ends where asked.
    #[default]
    Lossless,
    /// Exactly the requested range, re-encoding the video once.
    Exact,
}

impl TrimCut {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if passes a reference"
    )]
    const fn is_lossless(&self) -> bool {
        matches!(self, Self::Lossless)
    }
}

/// How large a video may come out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SizeChoice {
    /// As it is: never re-encoded for its size.
    #[default]
    Original,
    /// At most `max_bytes`, a ceiling and never a goal: a file that already fits is sent
    /// without re-encoding, and a re-encode never pads. The client puts the smaller of the
    /// person's choice and what the message has left; the SDK also holds it to
    /// [`crate::MAX_ATTACHMENT_BYTES`].
    FitTo {
        /// The ceiling, in bytes.
        max_bytes: u64,
    },
    /// Compacted once at a constant quality, keeping the source's resolution, frame rate,
    /// colour and audio tracks, and kept only when that saves at least a fifth of the part's own
    /// bytes (or, for a part over `max_bytes`, when it brings it under); otherwise sent as it
    /// would be without (the original, or its cut). Never lowers the quality further.
    Automatic {
        /// Only when the video is large for what it shows (the sender's preference); picked
        /// by hand, it is tried whatever its bitrate.
        only_if_large: bool,
        /// What the message has left for it, in bytes: the result never passes it. Held to
        /// [`crate::MAX_ATTACHMENT_BYTES`].
        #[serde(default = "max_attachment_bytes")]
        max_bytes: u64,
    },
    /// A smaller file: the frame rate lowered first (at most 30 a second), then the quality,
    /// then the resolution as `max_bytes` needs, all agreed to by choosing it. Kept when it
    /// saves at least a fifth of the part (or brings a part over `max_bytes` under); audio
    /// tracks, colour and HDR are never given up for it.
    Smaller {
        /// What the message has left for it, in bytes; held to
        /// [`crate::MAX_ATTACHMENT_BYTES`].
        max_bytes: u64,
    },
}

impl SizeChoice {
    const fn is_original(&self) -> bool {
        matches!(self, Self::Original)
    }
}

/// Whether an attachment is anonymized, and what happens to a file the SDK cannot clean.
///
/// Read from a stored draft, `true` and `false` (the earlier boolean) are [`Self::Required`] and
/// [`Self::Off`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub enum Anonymize {
    /// The bytes go as staged.
    #[default]
    Off,
    /// Cleaned; any file the SDK cannot clean is refused, never sent as it is.
    Required,
    /// Cleaned when the SDK can clean its kind of file, told by its magic bytes only: pictures
    /// (JPEG, PNG, GIF, WebP), audio (Ogg, WAV, FLAC, MP3, M4A) and video (MP4, MOV, Matroska,
    /// `WebM`). A file it recognises but cannot clean (HEIC and other HEIF, AVIF, TIFF, camera
    /// RAW, JPEG 2000, JPEG XL, BMP, ICO, PSD, QOI; AIFF, CAF, WMA, AMR, raw AAC, AVI, RF64,
    /// fragmented MP4) or a damaged one is refused, as with [`Self::Required`]. Any other file
    /// (documents, text) goes unchanged under its own name, its metadata included.
    /// This is what a "new attachments are anonymized" default asks for, decided only at
    /// enqueue, so a file still copying needs no inspection first.
    WhereSupported,
}

impl Anonymize {
    /// True unless [`Self::Off`].
    #[must_use]
    pub const fn is_on(self) -> bool {
        !matches!(self, Self::Off)
    }
}

impl<'de> Deserialize<'de> for Anonymize {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        /// The current form, or the boolean drafts stored before [`Anonymize::WhereSupported`].
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Flag(bool),
            Named(Named),
        }
        #[derive(Deserialize)]
        enum Named {
            Off,
            Required,
            WhereSupported,
        }
        Ok(match Stored::deserialize(deserializer)? {
            Stored::Flag(false) | Stored::Named(Named::Off) => Self::Off,
            Stored::Flag(true) | Stored::Named(Named::Required) => Self::Required,
            Stored::Named(Named::WhereSupported) => Self::WhereSupported,
        })
    }
}

impl AttachmentEdit {
    /// True when the edit changes nothing.
    #[must_use]
    pub const fn is_identity(&self) -> bool {
        !self.anonymize.is_on()
            && !self.random_name
            && self.quarter_turns.is_multiple_of(4)
            && self.crop.is_none()
            && !self.exports()
    }

    /// True when the staged bytes may be rewritten (anonymizing, a turn, a crop, a trim or a
    /// size). With [`Anonymize::WhereSupported`] and nothing else, a file the SDK does not clean
    /// is left as it is.
    #[must_use]
    pub const fn rewrites_bytes(&self) -> bool {
        self.anonymize.is_on() || self.changes_pixels() || self.exports()
    }

    /// True when the edit cuts or resizes the media: a trim, or a size other than the
    /// original. The cut on a keyframe and the consented resolution only refine those.
    #[must_use]
    pub const fn exports(&self) -> bool {
        self.trim.is_some() || !self.size.is_original()
    }

    /// True when both edits write the same bytes from the same file: the same anonymizing (on
    /// or off), turns, crop, trim, cut, size and resolution, whatever they do to the name.
    #[must_use]
    pub fn writes_same_bytes(&self, other: &Self) -> bool {
        self.anonymize.is_on() == other.anonymize.is_on()
            && self.quarter_turns % 4 == other.quarter_turns % 4
            && self.crop == other.crop
            && self.trim == other.trim
            && self.cut == other.cut
            && self.size == other.size
            && self.allow_height == other.allow_height
            && self.frame_rate == other.frame_rate
    }

    /// True when pixels must change (turns or a crop), whatever anonymizing needs.
    #[must_use]
    pub const fn changes_pixels(&self) -> bool {
        !self.quarter_turns.is_multiple_of(4) || self.crop.is_some()
    }
}

/// An upload that always re-encodes to a fixed size, so it carries no metadata at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FixedImage {
    /// Profile photo: 512 × 512 (the backend's dimension limit), at most two MiB.
    Avatar,
    /// Profile banner: 1500 × 500 (3 : 1 until the backend states its ratio), at most two MiB.
    Banner,
    /// Server image: 512 × 512, at most two MiB (the backend's limits for a server icon).
    ServerIcon,
    /// Custom emoji: 320 × 320 PNG, at most 256 KiB (the backend's emoji cap). A GIF the
    /// backend takes as it is (no turn or crop, at most 512 px and 256 KiB once cleaned) goes
    /// unchanged, its animation kept. An animation for any target is written as a GIF at the
    /// target's size, smaller while it passes the cap.
    Emoji,
}

impl FixedImage {
    /// Output size in pixels, width then height.
    #[must_use]
    pub const fn size(self) -> (u32, u32) {
        match self {
            Self::Avatar | Self::ServerIcon => (512, 512),
            Self::Banner => (1500, 500),
            Self::Emoji => (320, 320),
        }
    }

    /// The backend's cap on the encoded bytes.
    #[must_use]
    pub const fn max_bytes(self) -> usize {
        match self {
            Self::Emoji => 256 * 1024,
            Self::Avatar | Self::Banner | Self::ServerIcon => 2 * 1024 * 1024,
        }
    }

    /// The largest side a picture sent unchanged may have (an emoji's GIF), in pixels.
    pub(crate) const UNCHANGED_SIDE_MOST: u32 = 512;
}

/// Raster formats the image path reads and writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImageFormat {
    /// JPEG.
    Jpeg,
    /// PNG, including APNG.
    Png,
    /// GIF, including animations.
    Gif,
    /// WebP, including animations.
    Webp,
}

impl ImageFormat {
    /// The label the backend's `*_format` fields and clients use, lowercase.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Jpeg => "jpeg",
            Self::Png => "png",
            Self::Gif => "gif",
            Self::Webp => "webp",
        }
    }

    /// The conventional file extension, without the dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            other => other.label(),
        }
    }

    /// True when `extension` (any case, no dot) is a common name for this format.
    #[must_use]
    pub fn accepts_extension(self, extension: &str) -> bool {
        let lower = extension.to_ascii_lowercase();
        match self {
            Self::Jpeg => matches!(lower.as_str(), "jpg" | "jpeg" | "jpe" | "jfif"),
            other => lower == other.label(),
        }
    }
}

/// What the image path can tell a client about a staged file before it is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ImageInfo {
    /// Container format.
    pub format: ImageFormat,
    /// Width as displayed (orientation applied), in pixels.
    pub width: u32,
    /// Height as displayed (orientation applied), in pixels.
    pub height: u32,
    /// More than one frame; such a file can be anonymized but not cropped or turned.
    pub animated: bool,
}

/// An automatic size stored before it held a ceiling: the attachment limit.
const fn max_attachment_bytes() -> u64 {
    crate::MAX_ATTACHMENT_BYTES
}

#[cfg(test)]
mod tests {
    //! The identity edit must stay the one case that never touches bytes.

    use super::*;

    #[test]
    fn the_default_edit_is_the_identity() {
        assert!(AttachmentEdit::default().is_identity());
    }

    #[test]
    fn a_random_name_alone_is_not_the_identity_but_rewrites_nothing() {
        let edit = AttachmentEdit {
            random_name: true,
            ..AttachmentEdit::default()
        };
        assert!(!edit.is_identity() && !edit.rewrites_bytes());
    }

    #[test]
    fn four_turns_change_no_pixels() {
        let edit = AttachmentEdit {
            quarter_turns: 4,
            ..AttachmentEdit::default()
        };
        assert!(edit.is_identity() && !edit.changes_pixels());
    }

    #[test]
    fn anonymizing_alone_leaves_pixels_to_the_cleaner() {
        let edit = AttachmentEdit {
            anonymize: Anonymize::Required,
            ..AttachmentEdit::default()
        };
        assert!(!edit.is_identity() && !edit.changes_pixels());
    }

    #[test]
    fn anonymizing_where_supported_may_rewrite_but_changes_no_pixels() {
        let edit = AttachmentEdit {
            anonymize: Anonymize::WhereSupported,
            ..AttachmentEdit::default()
        };
        assert!(edit.rewrites_bytes() && !edit.changes_pixels() && !edit.is_identity());
    }

    #[test]
    fn a_stored_boolean_reads_as_off_or_required() {
        let read = |json: &str| {
            serde_json::from_str::<AttachmentEdit>(json)
                .unwrap()
                .anonymize
        };
        let edit = |flag: &str| format!(r#"{{"anonymize":{flag},"quarter_turns":0,"crop":null}}"#);
        assert_eq!(read(&edit("false")), Anonymize::Off);
        assert_eq!(read(&edit("true")), Anonymize::Required);
        assert_eq!(
            read(&edit(r#""WhereSupported""#)),
            Anonymize::WhereSupported
        );
    }

    #[test]
    fn every_value_survives_a_round_trip() {
        for anonymize in [
            Anonymize::Off,
            Anonymize::Required,
            Anonymize::WhereSupported,
        ] {
            let edit = AttachmentEdit {
                anonymize,
                ..AttachmentEdit::default()
            };
            let json = serde_json::to_string(&edit).unwrap();
            assert_eq!(serde_json::from_str::<AttachmentEdit>(&json).unwrap(), edit);
        }
    }

    #[test]
    fn a_size_or_a_cut_mode_changes_the_bytes_written() {
        let fit = AttachmentEdit {
            size: SizeChoice::FitTo { max_bytes: 10 },
            ..AttachmentEdit::default()
        };
        assert!(fit.exports() && fit.rewrites_bytes() && !fit.is_identity());
        assert!(!fit.writes_same_bytes(&AttachmentEdit::default()));
        let exact = AttachmentEdit {
            cut: TrimCut::Exact,
            ..AttachmentEdit::default()
        };
        assert!(!exact.writes_same_bytes(&AttachmentEdit::default()));
        let lower = AttachmentEdit {
            allow_height: Some(720),
            ..fit
        };
        assert!(!lower.writes_same_bytes(&fit));
    }

    #[test]
    fn an_old_draft_reads_as_original_lossless() {
        let edit: AttachmentEdit =
            serde_json::from_str(r#"{"anonymize":"Off","quarter_turns":0,"crop":null}"#).unwrap();
        assert_eq!(edit.cut, TrimCut::Lossless);
        assert_eq!(edit.size, SizeChoice::Original);
        assert_eq!(edit.allow_height, None);
        assert!(edit.is_identity());
        let fit = AttachmentEdit {
            size: SizeChoice::FitTo {
                max_bytes: 25 << 20,
            },
            cut: TrimCut::Exact,
            allow_height: Some(720),
            ..AttachmentEdit::default()
        };
        let json = serde_json::to_string(&fit).unwrap();
        assert_eq!(serde_json::from_str::<AttachmentEdit>(&json).unwrap(), fit);
    }

    #[test]
    fn jpeg_names_are_matched_case_insensitively() {
        assert!(ImageFormat::Jpeg.accepts_extension("JPEG"));
        assert!(!ImageFormat::Png.accepts_extension("jpg"));
    }
}
