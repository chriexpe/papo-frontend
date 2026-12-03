//! The metadata elements' walk: the EBML header, `Info`, `Tracks`, the seek head and the cues,
//! each child checked against the schema (`schema`), and a Vorbis or FLAC `CodecPrivate`
//! neutralized (`codec_config`).

use super::Walk;
use super::element::Element;
use super::ids::{
    CLUSTER, CODEC_ID, CODEC_PRIVATE, CUES, DOC_TYPE, INFO, SEEK, SEEK_HEAD, SEEK_ID,
    SEEK_POSITION, TRACK_ENTRY, TRACK_NUMBER, TRACK_TYPE, TRACKS,
};
use super::schema::{self, Rule};
use crate::av_containers::{AvError, UnsupportedMedia, codec_config};

const VIDEO_TRACK: u64 = 1;
const AUDIO_TRACK: u64 = 2;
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

    /// Every child of `element` checked against the schema.
    pub(super) fn master(&mut self, payload: &[u8], element: &Element) -> Result<(), AvError> {
        let parent = element.id;
        self.children(payload, element, |walk, child, bytes| {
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
        self.children(payload, entry, |_, child, bytes| {
            match child.id {
                TRACK_NUMBER => number = Some(unsigned(bytes)?),
                TRACK_TYPE => kind = Some(unsigned(bytes)?),
                CODEC_ID => codec = Some(bytes.to_vec()),
                CODEC_PRIVATE => private = Some((child.payload, bytes.to_vec())),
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
        match codec.as_deref() {
            Some(b"A_VORBIS") => codec_config::vorbis(&bytes, at, &mut self.patch),
            Some(b"A_FLAC") => {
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
