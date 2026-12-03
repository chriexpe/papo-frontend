//! Ogg keep-list for one logical stream of Opus, Vorbis or FLAC: the identification header, an
//! empty comment header (no vendor string, no comments), the codec's other required headers, and
//! the audio pages.
//!
//! The header packets are rewritten onto fresh pages; every audio page is copied with its body,
//! lacing, flags and granule position unchanged, renumbered and given a new CRC. Ogg FLAC keeps
//! `SEEKTABLE` and drops pictures, application data, cue sheets and padding, with the
//! identification packet's header count updated. Several or chained streams are refused
//! (`UnsupportedMedia::Multiplexed`), as are other codecs (`UnsupportedMedia::Codec`); a page
//! whose CRC does not match, or bytes that are not a page, are malformed.

use super::{AvError, UnsupportedMedia, Walked, crc, stream};
use std::io::{BufRead, Read, Seek, Write};

const CONTINUED: u8 = 0x01;
const FIRST: u8 = 0x02;
const LAST: u8 = 0x04;
const PAGE_HEADER_BYTES: usize = 27;
/// Packets the keep-list writes back (identification, Vorbis setup, FLAC seek table) are held in
/// memory up to this size; a larger one is refused. Discarded packets are never held.
const MAX_KEPT_PACKET_BYTES: u64 = 1024 * 1024;
/// Header packets of an Ogg FLAC stream, at most.
const MAX_HEADER_PACKETS: usize = 64;
const OPUS_TAGS: &[u8] = b"OpusTags\0\0\0\0\0\0\0\0";
const VORBIS_COMMENT: &[u8] = b"\x03vorbis\0\0\0\0\0\0\0\0\x01";
const FLAC_COMMENT_BODY: &[u8] = &[0; 8];
const FLAC_COMMENT: u8 = 4;
const FLAC_SEEKTABLE: u8 = 3;
const FLAC_LAST_BLOCK: u8 = 0x80;
/// `\x7FFLAC`, version, header count, `fLaC`, then the `STREAMINFO` block.
const FLAC_IDENT_BYTES: usize = 13 + 4 + 34;
/// Vorbis's identification header.
const VORBIS_IDENT_BYTES: usize = 30;
/// Opus's identification header with channel mapping family 0; another family adds a stream
/// count, a coupled count and one byte per channel.
const OPUS_IDENT_BYTES: usize = 19;
/// A FLAC seek point.
const SEEK_POINT_BYTES: usize = 18;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Codec {
    Opus,
    Vorbis,
    Flac,
}

/// One page as read.
struct Page {
    flags: u8,
    granule: [u8; 8],
    serial: u32,
    sequence: u32,
    lacing: Vec<u8>,
    body: Vec<u8>,
}

impl Page {
    fn bytes(&self, sequence: u32) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(PAGE_HEADER_BYTES + self.lacing.len() + self.body.len());
        bytes.extend_from_slice(b"OggS\0");
        bytes.push(self.flags);
        bytes.extend_from_slice(&self.granule);
        bytes.extend_from_slice(&self.serial.to_le_bytes());
        bytes.extend_from_slice(&sequence.to_le_bytes());
        bytes.extend_from_slice(&[0; 4]);
        bytes.push(u8::try_from(self.lacing.len()).unwrap_or(u8::MAX));
        bytes.extend_from_slice(&self.lacing);
        bytes.extend_from_slice(&self.body);
        let sum = crc::ogg(&bytes);
        bytes[22..26].copy_from_slice(&sum.to_le_bytes());
        bytes
    }
}

/// Reads the next page; `None` at the end of the source. Checks the capture pattern, version,
/// flags and CRC.
fn read_page<R: Read>(src: &mut R) -> Result<Option<Page>, AvError> {
    let mut header = [0_u8; PAGE_HEADER_BYTES];
    let read = stream::read_up_to(src, &mut header)?;
    if read == 0 {
        return Ok(None);
    }
    if read < PAGE_HEADER_BYTES || &header[..5] != b"OggS\0" || header[5] & !0x07 != 0 {
        return Err(AvError::Malformed);
    }
    let mut lacing = vec![0_u8; usize::from(header[26])];
    stream::read_exact(src, &mut lacing)?;
    let mut body = vec![0_u8; lacing.iter().map(|&value| usize::from(value)).sum()];
    stream::read_exact(src, &mut body)?;
    let stored = u32::from_le_bytes([header[22], header[23], header[24], header[25]]);
    header[22..26].fill(0);
    let sum = crc::ogg_update(crc::ogg_update(crc::ogg(&header), &lacing), &body);
    if sum != stored {
        return Err(AvError::Malformed);
    }
    Ok(Some(Page {
        flags: header[5],
        granule: header[6..14].try_into().map_err(|_| AvError::Malformed)?,
        serial: u32::from_le_bytes([header[14], header[15], header[16], header[17]]),
        sequence: u32::from_le_bytes([header[18], header[19], header[20], header[21]]),
        lacing,
        body,
    }))
}

/// A header packet: its bytes when kept small enough to hold, and its whole length.
#[derive(Default)]
struct Packet {
    bytes: Vec<u8>,
    length: u64,
}

impl Packet {
    fn push(&mut self, part: &[u8]) {
        self.length += part.len() as u64;
        if self.length <= MAX_KEPT_PACKET_BYTES {
            self.bytes.extend_from_slice(part);
        }
    }

    /// The packet's bytes, or a refusal when it was too large to hold.
    fn held(&self) -> Result<&[u8], AvError> {
        if self.length > MAX_KEPT_PACKET_BYTES {
            return Err(AvError::Malformed);
        }
        Ok(&self.bytes)
    }
}

/// The stream's header packets, read from its first pages; the source is left at the first
/// audio page.
struct Headers {
    codec: Codec,
    serial: u32,
    packets: Vec<Packet>,
    /// The header pages were numbered 0, 1, 2… in order.
    numbered: bool,
}

fn read_headers<R: Read>(src: &mut R) -> Result<Headers, AvError> {
    let first = read_page(src)?.ok_or(AvError::Malformed)?;
    if first.flags & FIRST == 0 || first.flags & CONTINUED != 0 {
        return Err(AvError::Malformed);
    }
    let complete = first.lacing.last().is_some_and(|&value| value < 255);
    let one_packet = first.lacing[..first.lacing.len().saturating_sub(1)]
        .iter()
        .all(|&value| value == 255);
    if !complete || !one_packet {
        return Err(AvError::Malformed);
    }
    let codec = codec(&first.body)?;
    let wanted = match codec {
        Codec::Opus => 2,
        Codec::Vorbis => 3,
        Codec::Flac => flac_header_count(&first.body)?,
    };
    let mut ident = Packet::default();
    ident.push(&first.body);
    let mut packets = vec![ident];
    let mut numbered = first.sequence == 0;
    let mut expected_sequence = first.sequence.wrapping_add(1);
    let mut open: Option<Packet> = None;
    while packets.len() < wanted {
        let page = read_page(src)?.ok_or(AvError::Malformed)?;
        if page.flags & FIRST != 0 || page.serial != first.serial {
            return Err(AvError::Unsupported(UnsupportedMedia::Multiplexed));
        }
        if (page.flags & CONTINUED != 0) != open.is_some() {
            return Err(AvError::Malformed);
        }
        numbered &= page.sequence == expected_sequence;
        expected_sequence = page.sequence.wrapping_add(1);
        let mut at = 0;
        for &value in &page.lacing {
            if packets.len() == wanted {
                // Audio must start on a fresh page.
                return Err(AvError::Malformed);
            }
            let end = at + usize::from(value);
            open.get_or_insert_with(Packet::default)
                .push(&page.body[at..end]);
            at = end;
            if value < 255 {
                packets.extend(open.take());
            }
        }
    }
    if open.is_some() {
        return Err(AvError::Malformed);
    }
    Ok(Headers {
        codec,
        serial: first.serial,
        packets,
        numbered,
    })
}

fn codec(ident: &[u8]) -> Result<Codec, AvError> {
    if ident.starts_with(b"OpusHead") {
        Ok(Codec::Opus)
    } else if ident.starts_with(b"\x01vorbis") {
        Ok(Codec::Vorbis)
    } else if ident.starts_with(b"\x7FFLAC") {
        Ok(Codec::Flac)
    } else {
        Err(AvError::Unsupported(UnsupportedMedia::Codec))
    }
}

/// Ogg FLAC's header packet count, from its identification packet (the identification itself
/// included). An unknown count (zero) is refused.
fn flac_header_count(ident: &[u8]) -> Result<usize, AvError> {
    if ident.len() != FLAC_IDENT_BYTES || &ident[9..13] != b"fLaC" || ident[5] != 1 {
        return Err(AvError::Malformed);
    }
    let count = usize::from(u16::from_be_bytes([ident[7], ident[8]]));
    if count == 0 || count + 1 > MAX_HEADER_PACKETS {
        return Err(AvError::Malformed);
    }
    Ok(count + 1)
}

/// The header packets as the keep-list writes them.
fn kept_headers(headers: &Headers) -> Result<Vec<Vec<u8>>, AvError> {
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
        if (table.len() - 4) % SEEK_POINT_BYTES != 0 {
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
fn header_pages(serial: u32, packets: &[Vec<u8>]) -> Vec<Page> {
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

fn lacing_of(length: usize) -> Vec<u8> {
    let mut lacing = vec![255_u8; length / 255];
    lacing.push(u8::try_from(length % 255).unwrap_or(0));
    lacing
}

/// Whether a packet starting with `start` may be an audio packet of `codec`: not a header in
/// disguise (Vorbis headers have bit 0 set, Opus headers start `OpusHead`/`OpusTags`), and an
/// Ogg FLAC packet starts with a frame's sync code.
fn audio_packet(codec: Codec, start: &[u8]) -> bool {
    match codec {
        Codec::Opus => !start.starts_with(b"OpusHead") && !start.starts_with(b"OpusTags"),
        Codec::Vorbis => start.first().is_none_or(|byte| byte & 1 == 0),
        Codec::Flac => start.len() >= 2 && start[0] == 0xFF && start[1] & 0xFE == 0xF8,
    }
}

/// The starts of the packets that begin on `page`.
fn packet_starts(page: &Page) -> impl Iterator<Item = &[u8]> {
    let mut at = 0;
    let mut starts_here = page.flags & CONTINUED == 0;
    page.lacing.iter().filter_map(move |&value| {
        let start = starts_here.then(|| &page.body[at..]);
        at += usize::from(value);
        starts_here = value < 255;
        start
    })
}

/// Walks the audio pages after the headers: one stream, nothing after its last page, no page
/// that is not a page, no packet that is not audio. Returns whether they were numbered on from
/// `expected`.
fn audio_pages<R: Read>(
    src: &mut R,
    codec: Codec,
    serial: u32,
    mut expected: u32,
    mut each: impl FnMut(&Page) -> Result<(), AvError>,
) -> Result<bool, AvError> {
    let mut numbered = true;
    let mut ended = false;
    let mut count = 0_u64;
    while let Some(page) = read_page(src)? {
        if ended || page.flags & FIRST != 0 || page.serial != serial {
            return Err(AvError::Unsupported(UnsupportedMedia::Multiplexed));
        }
        if count == 0 && page.flags & CONTINUED != 0 {
            return Err(AvError::Malformed);
        }
        if !packet_starts(&page).all(|start| audio_packet(codec, start)) {
            return Err(AvError::Malformed);
        }
        numbered &= page.sequence == expected;
        expected = page.sequence.wrapping_add(1);
        ended = page.flags & LAST != 0;
        each(&page)?;
        count += 1;
    }
    if count == 0 {
        return Err(AvError::Empty);
    }
    Ok(numbered)
}

pub(super) fn walk<R: BufRead + Seek>(src: &mut R) -> Result<Walked, AvError> {
    let headers = read_headers(src)?;
    let kept = kept_headers(&headers)?;
    let unchanged = kept.len() == headers.packets.len()
        && kept
            .iter()
            .zip(&headers.packets)
            .all(|(kept, packet)| packet.length == kept.len() as u64 && packet.bytes == *kept);
    let first_audio =
        u32::try_from(header_pages(headers.serial, &kept).len()).map_err(|_| AvError::Malformed)?;
    let numbered = audio_pages(src, headers.codec, headers.serial, first_audio, |_| Ok(()))?;
    Ok(Walked {
        clean: unchanged && headers.numbered && numbered,
    })
}

pub(super) fn clean<R: BufRead + Seek>(src: &mut R, out: &mut dyn Write) -> Result<(), AvError> {
    let headers = read_headers(src)?;
    let kept = kept_headers(&headers)?;
    let mut sequence = 0_u32;
    for page in header_pages(headers.serial, &kept) {
        stream::write_all(out, &page.bytes(sequence))?;
        sequence = sequence.wrapping_add(1);
    }
    audio_pages(src, headers.codec, headers.serial, sequence, |page| {
        stream::write_all(out, &page.bytes(sequence))?;
        sequence = sequence.wrapping_add(1);
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests;
