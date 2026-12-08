//! Matroska and `WebM`, neutralized in place: elements outside the keep-list (`schema`) become
//! `Void` elements of the same total size, so Cues and the seek head stay right and the frames
//! are identical by construction.
//!
//! Kept: the EBML header's own fields; in `Info` the timestamp scale and duration, with the
//! muxing and writing applications' names zeroed; video and audio `TrackEntry`s without their
//! names, a Vorbis or FLAC `CodecPrivate` with its comments neutralized (`codec_config`);
//! clusters with the blocks of those tracks; cues; seek entries that point at kept elements.
//! Voided: `Tags`, `Chapters`, `Attachments`, `CRC-32` (the bytes it covers change), the title,
//! date, UUIDs and file names in `Info`, every track that is not video or audio and its blocks,
//! and anything else the schema does not list. Only the segment and its clusters may have an
//! unknown size (a browser's live recording); whatever follows a sized segment is cut, and a
//! second segment or encrypted content is refused.

mod element;
mod ids;
mod metadata;
mod schema;

use super::{AvError, UnsupportedMedia, Walked, patch::Patch, stream};
use element::{Element, VOID};
use ids::{
    ATTACHMENTS, BLOCK, BLOCK_GROUP, CHAPTERS, CLUSTER, CUES, EBML, INFO, SEEK_HEAD, SEGMENT,
    SIMPLE_BLOCK, TAGS, TRACKS,
};
use schema::Rule;
use std::collections::BTreeSet;
use std::io::{BufRead, Read, Seek, Write};

/// Segment children that a cluster of unknown size ends at.
const SEGMENT_CHILDREN: [u32; 9] = [
    SEEK_HEAD,
    INFO,
    TRACKS,
    CLUSTER,
    CUES,
    CHAPTERS,
    TAGS,
    ATTACHMENTS,
    SEGMENT,
];
/// The most bytes of a metadata element (header, info, tracks, seek head, cues) or block group
/// held in memory.
const MAX_HELD_BYTES: u64 = 32 * 1024 * 1024;

/// The walk's state: the patch being built and what the tracks said.
struct Walk {
    patch: Patch,
    /// Track numbers of the kept (video and audio) tracks.
    kept: BTreeSet<u64>,
    /// Track numbers of the voided tracks.
    dropped: BTreeSet<u64>,
    tracks_seen: bool,
    /// Blocks of kept tracks.
    blocks: u64,
}

impl Walk {
    /// `element` (with a known end) becomes a `Void` of the same total size; a `Void` is zeroed.
    fn void(&mut self, element: &Element) -> Result<(), AvError> {
        let end = element.end.ok_or(AvError::Malformed)?;
        if element.id == VOID {
            self.patch.zero(element.payload, end - element.payload);
            return Ok(());
        }
        let header = element::void_header(end - element.at)?;
        self.patch.replace(element.at, &header);
        let payload = element.at + header.len() as u64;
        self.patch.zero(payload, end - payload);
        Ok(())
    }

    /// Calls `each` for every child of `element`, whose payload `payload` holds, with the child's
    /// own payload.
    fn children(
        &mut self,
        payload: &[u8],
        element: &Element,
        mut each: impl FnMut(&mut Self, &Element, &[u8]) -> Result<(), AvError>,
    ) -> Result<(), AvError> {
        let to = element.end.ok_or(AvError::Malformed)?;
        let index = |at: u64| usize::try_from(at - element.payload).map_err(|_| AvError::Malformed);
        let mut at = element.payload;
        while at < to {
            let child = element::parse(payload.get(index(at)?..).ok_or(AvError::Malformed)?, at)?;
            let end = child
                .end
                .filter(|end| *end <= to)
                .ok_or(AvError::Malformed)?;
            let bytes = payload
                .get(index(child.payload)?..index(end)?)
                .ok_or(AvError::Malformed)?;
            each(self, &child, bytes)?;
            at = end;
        }
        Ok(())
    }

    /// A block's track: kept blocks count, dropped tracks' blocks are voided, an unknown track
    /// is malformed.
    fn block(&mut self, element: &Element, track: u64) -> Result<(), AvError> {
        if self.kept.contains(&track) {
            self.blocks += 1;
            Ok(())
        } else if self.dropped.contains(&track) {
            self.void(element)
        } else {
            Err(AvError::Malformed)
        }
    }

    /// A block group holds exactly one block; a kept one's other fields follow the schema.
    fn block_group(&mut self, payload: &[u8], group: &Element) -> Result<(), AvError> {
        let mut tracks = Vec::new();
        self.children(payload, group, |_, child, bytes| {
            if child.id == BLOCK {
                tracks.push(block_track(bytes)?);
            }
            Ok(())
        })?;
        let [track] = tracks.as_slice() else {
            return Err(AvError::Malformed);
        };
        if !self.kept.contains(track) {
            return self.block(group, *track);
        }
        self.blocks += 1;
        self.children(payload, group, |walk, child, bytes| {
            if child.id == BLOCK {
                Ok(())
            } else {
                walk.field(BLOCK_GROUP, child, bytes)
            }
        })
    }
}

/// The track number a block starts with.
fn block_track(payload: &[u8]) -> Result<u64, AvError> {
    element::size(payload)?.0.ok_or(AvError::Malformed)
}

/// Reads a whole element's payload into memory, bounded.
fn hold<R: Read + Seek>(src: &mut R, element: &Element) -> Result<Vec<u8>, AvError> {
    let end = element.end.ok_or(AvError::Malformed)?;
    if end - element.at > MAX_HELD_BYTES {
        return Err(AvError::Malformed);
    }
    let length = usize::try_from(end - element.payload).map_err(|_| AvError::Malformed)?;
    let mut buffer = vec![0_u8; length];
    stream::seek(src, element.payload)?;
    stream::read_exact(src, &mut buffer)?;
    Ok(buffer)
}

/// Skips to `to`, reading sequentially.
fn skip_to<R: Read>(src: &mut R, from: u64, to: u64) -> Result<(), AvError> {
    let length = to.checked_sub(from).ok_or(AvError::Malformed)?;
    std::io::copy(&mut src.take(length), &mut std::io::sink())
        .map_err(|error| stream::source_error(&error))?;
    Ok(())
}

pub(super) fn patch<R: BufRead + Seek>(src: &mut R) -> Result<Patch, AvError> {
    let total = stream::length(src)?;
    stream::rewind(src)?;
    let mut walk = Walk {
        patch: Patch::new(total),
        kept: BTreeSet::new(),
        dropped: BTreeSet::new(),
        tracks_seen: false,
        blocks: 0,
    };
    let header = element::read(src, 0)?;
    if header.id != EBML {
        return Err(AvError::Malformed);
    }
    walk.header(&hold(src, &header)?, &header)?;
    let segment_at = header.end.ok_or(AvError::Malformed)?;
    stream::seek(src, segment_at)?;
    let segment = element::read(src, segment_at)?;
    if segment.id != SEGMENT {
        return Err(AvError::Malformed);
    }
    let segment_end = segment.end.unwrap_or(total);
    if segment_end > total {
        return Err(AvError::Malformed);
    }
    let mut at = segment.payload;
    while at < segment_end {
        stream::seek(src, at)?;
        let child = element::read(src, at)?;
        let end = match child.id {
            CLUSTER => cluster(&mut walk, src, &child, segment_end)?,
            SEEK_HEAD | INFO | TRACKS | CUES => {
                let payload = hold(src, &child)?;
                match child.id {
                    SEEK_HEAD => walk.seek_head(&payload, &child)?,
                    TRACKS => walk.tracks(&payload, &child)?,
                    _ => walk.master(&payload, &child)?,
                }
                child.end.ok_or(AvError::Malformed)?
            }
            SEGMENT | EBML => return Err(AvError::Unsupported(UnsupportedMedia::Multiplexed)),
            _ => {
                walk.void(&child)?;
                child.end.ok_or(AvError::Malformed)?
            }
        };
        if end > segment_end {
            return Err(AvError::Malformed);
        }
        at = end;
    }
    if segment_end < total {
        stream::seek(src, segment_end)?;
        let mut next = [0_u8; 4];
        let read = stream::read_up_to(src, &mut next)?;
        if read == 4 && next == SEGMENT.to_be_bytes() {
            return Err(AvError::Unsupported(UnsupportedMedia::Multiplexed));
        }
        walk.patch.end = segment_end;
    }
    if !walk.tracks_seen || walk.blocks == 0 {
        return Err(AvError::Empty);
    }
    walk.patch.seal()?;
    Ok(walk.patch)
}

/// Walks one cluster sequentially, returning where it ends: its size, or for an unknown size
/// the next segment-level element or the segment's end.
fn cluster<R: BufRead + Seek>(
    walk: &mut Walk,
    src: &mut R,
    cluster: &Element,
    segment_end: u64,
) -> Result<u64, AvError> {
    if !walk.tracks_seen {
        return Err(AvError::Malformed);
    }
    let limit = cluster.end.unwrap_or(segment_end);
    if limit > segment_end {
        return Err(AvError::Malformed);
    }
    let mut at = cluster.payload;
    while at < limit {
        let child = element::read(src, at)?;
        if cluster.end.is_none() && SEGMENT_CHILDREN.contains(&child.id) {
            return Ok(at);
        }
        let end = child
            .end
            .filter(|end| *end <= limit)
            .ok_or(AvError::Malformed)?;
        let read_to = match child.id {
            SIMPLE_BLOCK => {
                let mut head = [0_u8; 8];
                let available = usize::try_from((end - child.payload).min(8)).unwrap_or(0);
                stream::read_exact(src, &mut head[..available])?;
                walk.block(&child, block_track(&head[..available])?)?;
                child.payload + available as u64
            }
            BLOCK_GROUP => {
                walk.block_group(&hold(src, &child)?, &child)?;
                end
            }
            _ if schema::rule(CLUSTER, child.id) == Rule::Integer => {
                if end - child.payload > 8 {
                    return Err(AvError::Malformed);
                }
                child.payload
            }
            _ => {
                walk.void(&child)?;
                child.payload
            }
        };
        skip_to(src, read_to, end)?;
        at = end;
    }
    Ok(limit)
}

pub(super) fn walk<R: BufRead + Seek>(src: &mut R) -> Result<Walked, AvError> {
    let patch = patch(src)?;
    let total = stream::length(src)?;
    Ok(Walked {
        clean: patch.satisfied(src, total)?,
    })
}

pub(super) fn clean<R: BufRead + Seek>(src: &mut R, out: &mut dyn Write) -> Result<(), AvError> {
    patch(src)?.apply(src, out)
}

#[cfg(test)]
mod tests;
