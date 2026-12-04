//! The metadata elements' walk: the EBML header, `Info`, `Tracks`, the seek head and the cues,
//! each child checked against the schema (`schema`), and a Vorbis or FLAC `CodecPrivate`
//! neutralized (`codec_config`).

use super::Walk;
use super::element::Element;
use super::ids::{
    BLOCK_ADDITION_MAPPING, BLOCK_MORE, CLUSTER, CODEC_ID, CODEC_PRIVATE, CONTENT_ENCODING,
    CUE_POINT, CUE_REFERENCE, CUE_TRACK_POSITIONS, CUES, DOC_TYPE, INFO, SEEK, SEEK_HEAD, SEEK_ID,
    SEEK_POSITION, TRACK_ENTRY, TRACK_NUMBER, TRACK_TYPE, TRACKS,
};
use super::schema::{self, Rule};
use crate::av_containers::codec_config::{self, Xiph};
use crate::av_containers::{AvError, UnsupportedMedia};

const VIDEO_TRACK: u64 = 1;
const AUDIO_TRACK: u64 = 2;
/// Children the specification lets repeat inside a kept master; any other may appear once.
const REPEATABLE: [u32; 6] = [
    BLOCK_ADDITION_MAPPING,
    CONTENT_ENCODING,
    CUE_POINT,
    CUE_TRACK_POSITIONS,
    CUE_REFERENCE,
    BLOCK_MORE,
];

/// Seek entries may point only at these: the rest are voided.
const SEEK_TARGETS: [u32; 5] = [SEEK_HEAD, INFO, TRACKS, CLUSTER, CUES];

/// An unsigned integer element's value (at most 8 bytes).
fn unsigned(bytes: &[u8]) -> Result<u64, AvError> {
    if bytes.len() > 8 {
        return Err(AvError::Malformed);
    }
    Ok(bytes
        .iter()
        .fold(0, |value, &byte| (value << 8) | u64::from(byte)))
}

/// Printable ASCII, then nothing but zero padding.
fn plain_text(bytes: &[u8]) -> bool {
    let text = bytes
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(bytes.len());
    bytes[..text]
        .iter()
        .all(|byte| (0x20..=0x7E).contains(byte))
        && bytes[text..].iter().all(|&byte| byte == 0)
}

impl Walk {
    /// One child of `parent`, checked or rewritten as the schema says.
    pub(super) fn field(
        &mut self,
        parent: u32,
        child: &Element,
        bytes: &[u8],
    ) -> Result<(), AvError> {
        let fits = match schema::rule(parent, child.id) {
            Rule::Integer => bytes.len() <= 8,
            Rule::Float => matches!(bytes.len(), 0 | 4 | 8),
            Rule::Text(most) => bytes.len() <= most && plain_text(bytes),
            Rule::Binary => true,
            Rule::Exactly(length) => bytes.len() == length,
            Rule::Master => return self.master(bytes, child),
            Rule::Zeroed => {
                self.patch.zero(child.payload, bytes.len() as u64);
                true
            }
            Rule::Refused => return Err(AvError::Unsupported(UnsupportedMedia::Codec)),
            Rule::Void => return self.void(child),
        };
        if fits {
            Ok(())
        } else {
            Err(AvError::Malformed)
        }
    }

    /// Every child of `element` checked against the schema; a kept child that may appear only
    /// once and appears again is malformed, since the copies could be read differently.
    pub(super) fn master(&mut self, payload: &[u8], element: &Element) -> Result<(), AvError> {
        let parent = element.id;
        let mut seen = std::collections::BTreeSet::new();
        self.children(payload, element, |walk, child, bytes| {
            let kept = schema::rule(parent, child.id) != Rule::Void;
            if kept && !REPEATABLE.contains(&child.id) && !seen.insert(child.id) {
                return Err(AvError::Malformed);
            }
            walk.field(parent, child, bytes)
        })
    }

    /// The EBML header: its fields, and a document type this walker reads.
    pub(super) fn header(&mut self, payload: &[u8], header: &Element) -> Result<(), AvError> {
        let mut doc_type = None;
        self.children(payload, header, |_, child, bytes| {
            if child.id == DOC_TYPE {
                doc_type = Some(bytes.to_vec());
            }
            Ok(())
        })?;
        match doc_type.as_deref() {
            Some(b"webm" | b"matroska") => self.master(payload, header),
            _ => Err(AvError::Unsupported(UnsupportedMedia::Container)),
        }
    }

    pub(super) fn tracks(&mut self, payload: &[u8], tracks: &Element) -> Result<(), AvError> {
        self.tracks_seen = true;
        self.children(payload, tracks, |walk, child, bytes| {
            if child.id == TRACK_ENTRY {
                walk.track(bytes, child)
            } else {
                walk.void(child)
            }
        })
    }

    /// A video or audio track is kept through the schema, its `CodecPrivate` neutralized where
    /// it can carry comments; any other track is voided, and its blocks with it.
    fn track(&mut self, payload: &[u8], entry: &Element) -> Result<(), AvError> {
        let mut number = None;
        let mut kind = None;
        let mut codec = None;
        let mut private = None;
        // Each of these decides how the track is cleaned: a second copy is refused, never
        // left to override the first.
        let once = |slot: bool| {
            if slot {
                Err(AvError::Malformed)
            } else {
                Ok(())
            }
        };
        self.children(payload, entry, |_, child, bytes| {
            match child.id {
                TRACK_NUMBER => {
                    once(number.is_some())?;
                    number = Some(unsigned(bytes)?);
                }
                TRACK_TYPE => {
                    once(kind.is_some())?;
                    kind = Some(unsigned(bytes)?);
                }
                CODEC_ID => {
                    once(codec.is_some())?;
                    codec = Some(bytes.to_vec());
                }
                CODEC_PRIVATE => {
                    once(private.is_some())?;
                    private = Some((child.payload, bytes.to_vec()));
                }
                _ => {}
            }
            Ok(())
        })?;
        let number = number.ok_or(AvError::Malformed)?;
        if self.kept.contains(&number) || self.dropped.contains(&number) {
            return Err(AvError::Malformed);
        }
        if !matches!(kind, Some(VIDEO_TRACK | AUDIO_TRACK)) {
            self.dropped.insert(number);
            return self.void(entry);
        }
        self.kept.insert(number);
        self.master(payload, entry)?;
        let Some((at, bytes)) = private else {
            return Ok(());
        };
        // A player matches the codec by its name before any padding; so does this.
        let codec = codec.as_deref().unwrap_or_default();
        let name = codec.split(|&byte| byte == 0).next().unwrap_or_default();
        let cleaned = [b"A_VORBIS".as_slice(), b"V_THEORA", b"A_FLAC"];
        if name != codec && cleaned.contains(&name)
            || cleaned
                .iter()
                .any(|known| name.starts_with(known) && name != *known)
        {
            return Err(AvError::Malformed);
        }
        match name {
            b"A_VORBIS" => codec_config::xiph(Xiph::Vorbis, &bytes, at, &mut self.patch),
            b"V_THEORA" => codec_config::xiph(Xiph::Theora, &bytes, at, &mut self.patch),
            b"A_FLAC" => {
                let blocks = bytes.strip_prefix(b"fLaC").ok_or(AvError::Malformed)?;
                codec_config::flac_blocks(blocks, at + 4, &mut self.patch)
            }
            _ => Ok(()),
        }
    }

    /// Seek entries that point at an element this walk voids are voided whole; the others keep
    /// their ID and position.
    pub(super) fn seek_head(&mut self, payload: &[u8], head: &Element) -> Result<(), AvError> {
        self.children(payload, head, |walk, seek, bytes| {
            if seek.id != SEEK {
                return walk.void(seek);
            }
            let mut target = None;
            walk.children(bytes, seek, |_, field, value| {
                if field.id == SEEK_ID {
                    target = Some(unsigned(value)?);
                }
                Ok(())
            })?;
            let kept =
                target.is_some_and(|target| SEEK_TARGETS.iter().any(|id| u64::from(*id) == target));
            if !kept {
                return walk.void(seek);
            }
            walk.children(bytes, seek, |walk, field, value| match field.id {
                SEEK_ID if value.len() <= 4 => Ok(()),
                SEEK_POSITION if value.len() <= 8 => Ok(()),
                SEEK_ID | SEEK_POSITION => Err(AvError::Malformed),
                _ => walk.void(field),
            })
        })
    }
}
