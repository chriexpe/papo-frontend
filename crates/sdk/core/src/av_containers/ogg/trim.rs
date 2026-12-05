//! Ogg Opus trimmed between packets. Only a stream whose audio packets all last the same is cut
//! (a recorder's 20 ms), so the grid is one packet, shifted by the pre-skip.
//!
//! The identification and comment headers stay as they were, except that a stream cut after its
//! start gets no pre-skip: its first kept packet decodes from its own start. The kept packets are
//! laid out on fresh pages with their granule positions counted from the new start, and the last
//! page's granule ends the stream exactly at the cut, so nothing outside the kept range decodes.
//!
//! The timeline is RFC 7845's (§4, §4.5). The first audio page's granule less the samples of the
//! packets it completes is the stream's starting offset, which may be positive (a live recording
//! starting some time after its clock). Every later page's granule is that offset plus every
//! sample completed so far, exactly. The last page may end the stream early, by at most the
//! samples of the packets completing on it (end trimming). A stream that breaks any of these
//! (a negative offset, or a page whose granule skips ahead of or falls behind its packets, as
//! when audio went missing before the encoder) is not cut: players time it by its granules and
//! play it by its packets, so no cut could land where it shows.

use super::{CONTINUED, FIRST, LAST, Page, read_page};
use crate::av_containers::{AvError, UnsupportedMedia, stream, trim::TrimGrid};
use std::io::{Read, Write};

/// Opus decodes at 48 kHz whatever its input rate.
const OPUS_RATE_HZ: u32 = 48_000;
/// Where the pre-skip sits in `OpusHead`.
const PRE_SKIP: std::ops::Range<usize> = 10..12;
/// A page is closed once its body reaches this many bytes (about a second of voice).
const PAGE_TARGET_BYTES: usize = 4096;
/// The longest Opus packet, in samples at 48 kHz (120 ms).
const MAX_PACKET_SAMPLES: u32 = 5760;
/// The most bytes of comment-header pages held while cutting: a larger one (pictures in the
/// tags) is a file this does not cut.
const MAX_COMMENT_BYTES: usize = 16 * 1024 * 1024;
/// The most bytes of one audio packet held: an Opus packet is at most 120 ms of 48 frames of
/// 1275 bytes.
const MAX_PACKET_BYTES: usize = 64 * 1024;
const NO_GRANULE: [u8; 8] = [0xFF; 8];

/// The stream's headers as found: the identification page and the comment header's pages.
struct Head {
    ident: Page,
    comment: Vec<Page>,
    pre_skip: u32,
}

/// What the audio pages say: the packets' common length, how many there are, the stream's
/// origin, and where the last page ends it, counted from the origin.
struct Audio {
    packet_samples: u32,
    packets: u64,
    /// The first audio page's granule less its packets' samples (RFC 7845 §4.5).
    origin: u64,
    /// The samples the stream plays, pre-skip included: its packets less the end trimming.
    final_granule: u64,
}

/// The samples one Opus packet decodes to (RFC 6716 §3.1), from its table-of-contents byte.
fn packet_samples(packet: &[u8]) -> Option<u32> {
    let toc = *packet.first()?;
    let config = toc >> 3;
    let frame = match config {
        0..=11 => [480, 960, 1920, 2880][usize::from(config % 4)],
        12..=15 => [480, 960][usize::from(config % 2)],
        _ => [120, 240, 480, 960][usize::from(config % 4)],
    };
    let frames = match toc & 0x03 {
        0 => 1,
        1 | 2 => 2,
        _ => u32::from(*packet.get(1)? & 0x3F),
    };
    let samples = frame * frames;
    (frames > 0 && samples <= MAX_PACKET_SAMPLES).then_some(samples)
}

/// Reads the identification page (an Opus one, else not trimmed) and the pages of the comment
/// header, which must end on a page of its own.
fn head<R: Read>(src: &mut R) -> Result<Head, AvError> {
    let ident = read_page(src)?.ok_or(AvError::Malformed)?;
    let one_packet = ident.lacing.last().is_some_and(|&value| value < 255)
        && ident.lacing[..ident.lacing.len() - 1]
            .iter()
            .all(|&value| value == 255);
    if ident.flags & FIRST == 0 || !one_packet {
        return Err(AvError::Malformed);
    }
    if !ident.body.starts_with(b"OpusHead") {
        return Err(AvError::Unsupported(UnsupportedMedia::Trim));
    }
    let skip = ident.body.get(PRE_SKIP).ok_or(AvError::Malformed)?;
    let pre_skip = u32::from(u16::from_le_bytes([skip[0], skip[1]]));
    let mut comment = Vec::new();
    let mut held = 0_usize;
    loop {
        let page = read_page(src)?.ok_or(AvError::Malformed)?;
        if page.serial != ident.serial || page.flags & FIRST != 0 {
            return Err(AvError::Unsupported(UnsupportedMedia::Multiplexed));
        }
        let ends = page.lacing.iter().position(|&value| value < 255);
        let done = match ends {
            None => false,
            Some(at) if at + 1 == page.lacing.len() => true,
            Some(_) => return Err(AvError::Malformed),
        };
        held += page.body.len();
        if held > MAX_COMMENT_BYTES {
            return Err(AvError::Unsupported(UnsupportedMedia::Trim));
        }
        comment.push(page);
        if done {
            return Ok(Head {
                ident,
                comment,
                pre_skip,
            });
        }
    }
}

/// Calls `each` with every audio packet in order, and the page granule where a packet ended
/// last on a page.
///
/// A granule position is signed (RFC 3533); a page on which no packet ends carries −1, and one
/// on which a packet ends a position from zero up (RFC 7845 §4), else the stream is
/// [`AvError::Malformed`].
fn packets<R: Read>(
    src: &mut R,
    serial: u32,
    mut each: impl FnMut(&[u8]) -> Result<(), AvError>,
) -> Result<Vec<(u64, u64)>, AvError> {
    let mut open: Vec<u8> = Vec::new();
    let mut ended = false;
    let mut count = 0_u64;
    // (packets completed so far, the page's granule) for each page where a packet ends.
    let mut granules = Vec::new();
    while let Some(page) = read_page(src)? {
        if ended || page.serial != serial || page.flags & FIRST != 0 {
            return Err(AvError::Unsupported(UnsupportedMedia::Multiplexed));
        }
        let continued = page.flags & CONTINUED != 0;
        let inside_packet = !open.is_empty();
        if continued != inside_packet {
            return Err(AvError::Malformed);
        }
        ended = page.flags & LAST != 0;
        let mut at = 0;
        let mut completed = false;
        for &value in &page.lacing {
            let end = at + usize::from(value);
            open.extend_from_slice(&page.body[at..end]);
            at = end;
            if open.len() > MAX_PACKET_BYTES {
                return Err(AvError::Malformed);
            }
            if value < 255 {
                each(&open)?;
                open.clear();
                count += 1;
                completed = true;
            }
        }
        if completed {
            let granule =
                u64::try_from(i64::from_le_bytes(page.granule)).map_err(|_| AvError::Malformed)?;
            granules.push((count, granule));
        }
    }
    if !open.is_empty() || !ended {
        return Err(AvError::Malformed);
    }
    Ok(granules)
}

/// A stream whose granules don't follow RFC 7845's timeline: playable, not cut.
fn off_timeline() -> AvError {
    AvError::Unsupported(UnsupportedMedia::Trim)
}

/// Reads the whole stream and proves it fits a grid.
fn audio<R: Read>(src: &mut R, head: &Head) -> Result<Audio, AvError> {
    let mut common = None;
    let granules = packets(src, head.ident.serial, |packet| {
        let samples = packet_samples(packet).ok_or(AvError::Malformed)?;
        if *common.get_or_insert(samples) != samples {
            return Err(AvError::Unsupported(UnsupportedMedia::Trim));
        }
        Ok(())
    })?;
    let packet_samples = common.ok_or(AvError::Empty)?;
    // A count past `u64` can't be a stream that fits this timeline: refused, never wrapped.
    let full = |count: u64| {
        count
            .checked_mul(u64::from(packet_samples))
            .ok_or_else(off_timeline)
    };
    let (&(first_count, first_granule), &(packets, last_granule)) = (
        granules.first().ok_or(AvError::Empty)?,
        granules.last().ok_or(AvError::Empty)?,
    );
    // A single page can't tell an origin from end trimming: a granule above its packets is an
    // origin, one within its last packet the end.
    let origin = if granules.len() == 1 {
        last_granule.saturating_sub(full(packets)?)
    } else {
        first_granule
            .checked_sub(full(first_count)?)
            .ok_or_else(off_timeline)?
    };
    // Where a page completing `count` packets ends: the origin plus their samples.
    let timeline = |count: u64| full(count)?.checked_add(origin).ok_or_else(off_timeline);
    // Every page but the last ends exactly where its packets do.
    for &(count, granule) in &granules[..granules.len() - 1] {
        if granule != timeline(count)? {
            return Err(off_timeline());
        }
    }
    // The last page ends the stream there, or earlier by no more than the samples of the
    // packets completing on it.
    let completed_before_last = granules
        .len()
        .checked_sub(2)
        .map_or(0, |before| granules[before].0);
    let on_last_page = full(packets - completed_before_last)?;
    let end_trimmed = timeline(packets)?
        .checked_sub(last_granule)
        .filter(|trimmed| *trimmed < on_last_page)
        .ok_or_else(off_timeline)?;
    // What a decoder plays, pre-skip included: the packets, less the end trimming (which is
    // under the last page's samples, so under all of them).
    let final_granule = full(packets)? - end_trimmed;
    if final_granule <= u64::from(head.pre_skip) {
        return Err(AvError::Unsupported(UnsupportedMedia::Trim));
    }
    Ok(Audio {
        packet_samples,
        packets,
        origin,
        final_granule,
    })
}

pub(in crate::av_containers) fn grid<R: Read>(src: &mut R) -> Result<Option<TrimGrid>, AvError> {
    let head = head(src)?;
    let audio = audio(src, &head)?;
    // A player places the first sample at the origin less the pre-skip (both FFmpeg and
    // GStreamer do), so its positions run that far ahead of the grid's.
    let start = audio.origin.saturating_sub(u64::from(head.pre_skip));
    Ok(TrimGrid::new(
        OPUS_RATE_HZ,
        audio.final_granule - u64::from(head.pre_skip),
        audio.packet_samples,
        head.pre_skip,
    )
    .map(|grid| grid.starting_at(start)))
}

pub(in crate::av_containers) fn trim<R: Read + std::io::Seek>(
    src: &mut R,
    out: &mut dyn Write,
    (start, end): (u64, u64),
) -> Result<(), AvError> {
    let found = head(src)?;
    let audio = audio(src, &found)?;
    let frame = u64::from(audio.packet_samples);
    let pre_skip = u64::from(found.pre_skip);
    // `start` and `end` are on the grid: packet boundaries less the pre-skip, or the ends.
    let first = if start == 0 {
        0
    } else {
        (start + pre_skip) / frame
    };
    let last = (end + pre_skip).div_ceil(frame).min(audio.packets);
    let final_granule = end + pre_skip - first * frame;
    drop(found);
    // The walk above proved the stream; this pass writes it.
    stream::rewind(src)?;
    let Head {
        mut ident, comment, ..
    } = head(src)?;
    let mut pages = Pages::new(ident.serial, out);
    if first > 0 {
        ident.body[PRE_SKIP].fill(0);
    }
    pages.copy(&ident)?;
    for page in &comment {
        pages.copy(page)?;
    }
    let mut index = 0_u64;
    packets(src, ident.serial, |packet| {
        if (first..last).contains(&index) {
            let granule = ((index - first + 1) * frame).min(final_granule);
            pages.packet(packet, granule)?;
        }
        index += 1;
        Ok(())
    })?;
    pages.finish()
}

/// Lays packets out on new pages, numbered on from the headers.
struct Pages<'a> {
    serial: u32,
    out: &'a mut dyn Write,
    sequence: u32,
    lacing: Vec<u8>,
    body: Vec<u8>,
    /// The granule of the last packet that ended on the page being filled.
    granule: Option<u64>,
    /// The page being filled starts inside a packet.
    continued: bool,
}

impl<'a> Pages<'a> {
    fn new(serial: u32, out: &'a mut dyn Write) -> Self {
        Self {
            serial,
            out,
            sequence: 0,
            lacing: Vec::new(),
            body: Vec::new(),
            granule: None,
            continued: false,
        }
    }

    /// Writes a page as it was, renumbered.
    fn copy(&mut self, page: &Page) -> Result<(), AvError> {
        stream::write_all(self.out, &page.bytes(self.sequence))?;
        self.sequence = self.sequence.wrapping_add(1);
        Ok(())
    }

    /// Adds a packet that ends the stream at `granule` samples.
    fn packet(&mut self, packet: &[u8], granule: u64) -> Result<(), AvError> {
        if self.body.len() >= PAGE_TARGET_BYTES {
            self.flush(0)?;
        }
        let mut at = 0;
        loop {
            if self.lacing.len() == 255 {
                self.flush(0)?;
            }
            let segment = (packet.len() - at).min(255);
            self.lacing
                .push(u8::try_from(segment).map_err(|_| AvError::Malformed)?);
            self.body.extend_from_slice(&packet[at..at + segment]);
            at += segment;
            if segment < 255 {
                break;
            }
        }
        self.granule = Some(granule);
        Ok(())
    }

    fn flush(&mut self, flags: u8) -> Result<(), AvError> {
        let continues = self.lacing.last() == Some(&255);
        let page = Page {
            flags: flags | if self.continued { CONTINUED } else { 0 },
            granule: self.granule.map_or(NO_GRANULE, u64::to_le_bytes),
            serial: self.serial,
            sequence: 0,
            lacing: std::mem::take(&mut self.lacing),
            body: std::mem::take(&mut self.body),
        };
        self.copy(&page)?;
        self.granule = None;
        self.continued = continues;
        Ok(())
    }

    /// Writes the last page, flagged the end of the stream.
    fn finish(mut self) -> Result<(), AvError> {
        if self.lacing.is_empty() {
            return Err(AvError::Empty);
        }
        self.flush(LAST)
    }
}

#[cfg(test)]
mod tests;
