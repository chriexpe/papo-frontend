//! The header packets as the Ogg keep-list writes them: the identification at its codec's exact
//! length, an empty comment header (no vendor, no comments), Vorbis's setup, Ogg FLAC's seek
//! table with the header count and last-block flags made right; and their layout on fresh pages.

use super::{CONTINUED, Codec, FIRST, Headers, Packet, Page};
use crate::av_containers::AvError;

pub(super) const OPUS_TAGS: &[u8] = b"OpusTags\0\0\0\0\0\0\0\0";
pub(super) const VORBIS_COMMENT: &[u8] = b"\x03vorbis\0\0\0\0\0\0\0\0\x01";
pub(super) const FLAC_COMMENT_BODY: &[u8] = &[0; 8];
pub(super) const FLAC_COMMENT: u8 = 4;
pub(super) const FLAC_SEEKTABLE: u8 = 3;
pub(super) const FLAC_LAST_BLOCK: u8 = 0x80;
/// `\x7FFLAC`, version, header count, `fLaC`, then the `STREAMINFO` block.
pub(super) const FLAC_IDENT_BYTES: usize = 13 + 4 + 34;
/// Vorbis's identification header.
pub(super) const VORBIS_IDENT_BYTES: usize = 30;
/// Opus's identification header with channel mapping family 0; another family adds a stream
/// count, a coupled count and one byte per channel.
pub(super) const OPUS_IDENT_BYTES: usize = 19;
/// A FLAC seek point.
pub(super) const SEEK_POINT_BYTES: usize = 18;

/// The header packets as the keep-list writes them.
pub(super) fn kept_headers(headers: &Headers) -> Result<Vec<Vec<u8>>, AvError> {
    let ident = headers.packets[0].held()?;
    if !ident_complete(headers.codec, ident) {
        return Err(AvError::Malformed);
    }
    match headers.codec {
        Codec::Opus => {
            if !headers.packets[1].bytes.starts_with(b"OpusTags") {
                return Err(AvError::Malformed);
            }
            Ok(vec![ident.to_vec(), OPUS_TAGS.to_vec()])
        }
        Codec::Vorbis => {
            let setup = headers.packets[2].held()?;
            if !headers.packets[1].bytes.starts_with(b"\x03vorbis")
                || !setup.starts_with(b"\x05vorbis")
            {
                return Err(AvError::Malformed);
            }
            Ok(vec![
                ident.to_vec(),
                VORBIS_COMMENT.to_vec(),
                setup.to_vec(),
            ])
        }
        Codec::Flac => flac_headers(ident, &headers.packets[1..]),
    }
}

/// The identification packet is exactly its codec's header, so nothing rides after it.
fn ident_complete(codec: Codec, ident: &[u8]) -> bool {
    match codec {
        Codec::Opus => {
            let (Some(&channels), Some(&family)) = (ident.get(9), ident.get(18)) else {
                return false;
            };
            let expected = if family == 0 {
                OPUS_IDENT_BYTES
            } else {
                OPUS_IDENT_BYTES + 2 + usize::from(channels)
            };
            ident.len() == expected
        }
        Codec::Vorbis => ident.len() == VORBIS_IDENT_BYTES,
        Codec::Flac => ident.len() == FLAC_IDENT_BYTES,
    }
}

/// Ogg FLAC: the comment block emptied, the seek table kept, the rest dropped; the count and the
/// last-block flags follow.
fn flac_headers(ident: &[u8], blocks: &[Packet]) -> Result<Vec<Vec<u8>>, AvError> {
    let kind = |packet: &Packet| packet.bytes.first().map(|byte| byte & !FLAC_LAST_BLOCK);
    let last = |packet: &Packet| {
        packet
            .bytes
            .first()
            .is_some_and(|byte| byte & FLAC_LAST_BLOCK != 0)
    };
    // The count and the last-block flag must agree, so no metadata block hides among the audio.
    let flagged_last = blocks.iter().position(last);
    if blocks.first().and_then(kind) != Some(FLAC_COMMENT) || flagged_last != Some(blocks.len() - 1)
    {
        return Err(AvError::Malformed);
    }
    let mut kept = vec![[[FLAC_COMMENT, 0, 0, 8].as_slice(), FLAC_COMMENT_BODY].concat()];
    if let Some(table) = blocks
        .iter()
        .find(|packet| kind(packet) == Some(FLAC_SEEKTABLE))
    {
        let mut table = table.held()?.to_vec();
        // A block header, then whole seek points: exactly as many bytes as the header says.
        let points = table.len().checked_sub(4).ok_or(AvError::Malformed)?;
        let declared =
            usize::from(table[1]) << 16 | usize::from(table[2]) << 8 | usize::from(table[3]);
        if points != declared || !points.is_multiple_of(SEEK_POINT_BYTES) {
            return Err(AvError::Malformed);
        }
        table[0] = FLAC_SEEKTABLE;
        kept.push(table);
    }
    if let Some(last) = kept.last_mut() {
        last[0] |= FLAC_LAST_BLOCK;
    }
    let mut ident = ident.to_vec();
    let count = u16::try_from(kept.len()).map_err(|_| AvError::Malformed)?;
    ident[7..9].copy_from_slice(&count.to_be_bytes());
    // STREAMINFO is never the last block: the comment follows it.
    ident[13] &= !FLAC_LAST_BLOCK;
    Ok([vec![ident], kept].concat())
}

/// Lays the header packets out on pages: the identification alone on the first, the rest from
/// the second page on, at most 255 lacing values a page, ending on a page boundary. Granule
/// positions are zero, or -1 on a page where no packet ends.
pub(super) fn header_pages(serial: u32, packets: &[Vec<u8>]) -> Vec<Page> {
    let page = |flags, lacing: Vec<u8>, body: Vec<u8>| Page {
        flags,
        granule: [0; 8],
        serial,
        sequence: 0,
        lacing,
        body,
    };
    let mut pages = vec![page(FIRST, lacing_of(packets[0].len()), packets[0].clone())];
    let mut segments: Vec<&[u8]> = Vec::new();
    for packet in &packets[1..] {
        let mut at = 0;
        for value in lacing_of(packet.len()) {
            let end = at + usize::from(value);
            segments.push(&packet[at..end]);
            at = end;
        }
    }
    let mut continued = false;
    for group in segments.chunks(255) {
        let lacing: Vec<u8> = group
            .iter()
            .map(|segment| u8::try_from(segment.len()).unwrap_or(u8::MAX))
            .collect();
        let flags = if continued { CONTINUED } else { 0 };
        continued = lacing.last() == Some(&255);
        let mut next = page(flags, lacing, group.concat());
        if next.lacing.iter().all(|&value| value == 255) {
            next.granule = [0xFF; 8];
        }
        pages.push(next);
    }
    pages
}

pub(super) fn lacing_of(length: usize) -> Vec<u8> {
    let mut lacing = vec![255_u8; length / 255];
    lacing.push(u8::try_from(length % 255).unwrap_or(0));
    lacing
}
