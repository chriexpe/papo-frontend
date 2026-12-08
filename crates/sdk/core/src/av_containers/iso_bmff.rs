//! MP4, MOV and M4A (ISO base media and `QuickTime` files), neutralized in place.
//!
//! Top level: one `ftyp` at the start, `moov` and `mdat` stay; `free`, `skip` and `wide` keep their type with
//! their payload zeroed; anything else (`uuid` with XMP, `meta`, a camera's thumbnail box)
//! becomes `free` with its payload zeroed. The movie box follows its own keep-list (`movie`).
//! Bytes of `mdat` that no kept track references (the samples of a dropped data track, padding,
//! anything hidden between chunks) are zeroed, and whatever follows the last box (a phone's
//! trailer) is cut. Offsets never move, so the media bytes are identical by construction.
//! Fragmented files (`moof`, `sidx`, `mvex`) are refused with
//! [`UnsupportedMedia::Fragmented`].

mod boxes;
mod entries;
mod movie;
mod samples;
mod timing;

pub(super) use timing::grid;

use super::{AvError, UnsupportedMedia, Walked, patch::Patch, stream};
use samples::Extent;
use std::io::{BufRead, Read, Seek, Write};

/// The largest `moov` read into memory; a larger one is refused.
const MAX_MOVIE_BYTES: u64 = 64 * 1024 * 1024;
/// The largest `ftyp`: its brands, 32 compatible ones at most.
const MAX_FILE_TYPE_BYTES: u64 = 16 + 4 * 32;
/// Top-level boxes, at most.
const MAX_TOP_LEVEL_BOXES: usize = 4096;

/// Where each `mdat`'s payload lies, from its start to its end.
type Payloads = Vec<(u64, u64)>;

/// Whether the file starts like an ISO base media or `QuickTime` file: an `ftyp` box that fits
/// the file, or (an older `QuickTime` file) a `moov`, `mdat`, `wide`, `free` or `skip` box that
/// fits and is followed by another such box. Text that happens to say "free" at its fifth byte
/// is not one.
pub(super) fn recognised<R: Read + Seek>(src: &mut R) -> Result<bool, AvError> {
    let total = stream::length(src)?;
    let Some(first) = top_level_header(src, 0, total)? else {
        return Ok(false);
    };
    let known = |kind: &[u8; 4]| {
        matches!(
            kind,
            b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip" | b"uuid"
        )
    };
    if &first.kind == b"ftyp" {
        return Ok(true);
    }
    if !known(&first.kind) || first.end == total {
        return Ok(false);
    }
    Ok(top_level_header(src, first.end, total)?.is_some_and(|next| known(&next.kind)))
}

pub(super) fn patch<R: BufRead + Seek>(src: &mut R) -> Result<Patch, AvError> {
    let total = stream::length(src)?;
    let mut patch = Patch::new(total);
    let mut movie = None;
    let mut payloads: Payloads = Vec::new();
    let mut at = 0_u64;
    let mut count = 0;
    while at < total {
        count += 1;
        if count > MAX_TOP_LEVEL_BOXES {
            return Err(AvError::Malformed);
        }
        let Some(header) = top_level_header(src, at, total)? else {
            // Not a box: trailing data, cut.
            patch.end = at;
            break;
        };
        match &header.kind {
            // One file type box, first: its brands, four bytes each, and nothing else.
            b"ftyp" if at == 0 => {
                let length = header.end - header.fields_end;
                if !(8..=MAX_FILE_TYPE_BYTES).contains(&length) || !length.is_multiple_of(4) {
                    return Err(AvError::Malformed);
                }
            }
            b"moov" => {
                if movie.is_some() {
                    return Err(AvError::Malformed);
                }
                let length = header.end - at;
                if length > MAX_MOVIE_BYTES {
                    return Err(AvError::Malformed);
                }
                let mut buffer =
                    vec![0_u8; usize::try_from(length).map_err(|_| AvError::Malformed)?];
                stream::seek(src, at)?;
                stream::read_exact(src, &mut buffer)?;
                movie = Some(movie::walk(&buffer, at, &mut patch)?);
            }
            b"mdat" => payloads.push((header.payload, header.end)),
            b"free" | b"skip" | b"wide" => {
                patch.zero(header.fields_end, header.end - header.fields_end);
            }
            b"moof" | b"sidx" | b"mfra" | b"styp" | b"ssix" | b"emsg" | b"prft" => {
                return Err(AvError::Unsupported(UnsupportedMedia::Fragmented));
            }
            _ => {
                patch.replace(at + 4, b"free");
                patch.zero(header.fields_end, header.end - header.fields_end);
            }
        }
        at = header.end;
    }
    let movie = movie.ok_or(AvError::Malformed)?;
    if movie.samples == 0 {
        return Err(AvError::Empty);
    }
    unreferenced(&mut patch, &payloads, movie.extents)?;
    patch.seal()?;
    Ok(patch)
}

/// A top-level box header read from the file, with file offsets; `None` where the bytes at `at`
/// are not a box (an unknown or unprintable type, or a size that does not fit).
fn top_level_header<R: Read + Seek>(
    src: &mut R,
    at: u64,
    total: u64,
) -> Result<Option<TopLevel>, AvError> {
    if total - at < 8 {
        return Ok(None);
    }
    stream::seek(src, at)?;
    let mut head = [0_u8; 16];
    let read = stream::read_up_to(src, &mut head)?;
    let size = u64::from(u32::from_be_bytes([head[0], head[1], head[2], head[3]]));
    let kind = [head[4], head[5], head[6], head[7]];
    if !kind
        .iter()
        .all(|byte| byte.is_ascii_graphic() || *byte == b' ')
    {
        return Ok(None);
    }
    let (length, fields) = match size {
        0 => (total - at, 8),
        1 if read == 16 => (
            u64::from_be_bytes(head[8..16].try_into().map_err(|_| AvError::Malformed)?),
            16,
        ),
        1 => return Ok(None),
        size => (size, 8),
    };
    let payload = if &kind == b"uuid" {
        fields + 16
    } else {
        fields
    };
    if length < payload || length > total - at {
        return Ok(None);
    }
    Ok(Some(TopLevel {
        kind,
        fields_end: at + fields,
        payload: at + payload,
        end: at + length,
    }))
}

struct TopLevel {
    kind: [u8; 4],
    fields_end: u64,
    payload: u64,
    end: u64,
}

/// Zeroes every byte of the `mdat` payloads that no kept chunk covers; a chunk outside every
/// `mdat` is malformed.
fn unreferenced(
    patch: &mut Patch,
    payloads: &Payloads,
    mut extents: Vec<Extent>,
) -> Result<(), AvError> {
    extents.sort_unstable();
    let mut merged: Vec<(u64, u64)> = Vec::with_capacity(extents.len());
    for extent in extents {
        let end = extent.at + extent.length;
        match merged.last_mut() {
            Some(last) if extent.at <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((extent.at, end)),
        }
    }
    // Both lists are sorted and disjoint: one pass places every chunk in its `mdat` and zeroes
    // the gaps between them.
    let mut payloads: Vec<(u64, u64)> = payloads.clone();
    payloads.sort_unstable();
    let mut chunks = merged.iter().peekable();
    for (start, end) in payloads {
        let mut cursor = start;
        while let Some(&&(from, to)) = chunks.peek() {
            if from >= end {
                break;
            }
            if from < start || to > end {
                return Err(AvError::Malformed);
            }
            patch.zero(cursor, from - cursor);
            cursor = to;
            chunks.next();
        }
        patch.zero(cursor, end - cursor);
    }
    if chunks.next().is_some() {
        return Err(AvError::Malformed);
    }
    Ok(())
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
