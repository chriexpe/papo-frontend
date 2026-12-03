//! Tags appended to audio files that carry no audio: `ID3v1` (with its enhanced `TAG+` block),
//! `APEv2`, `Lyrics3` v2 and an appended `ID3v2` with its footer. MP3 and FLAC files carry them;
//! both keep-lists drop them.

use super::{AvError, sniff, stream};
use std::io::{Read, Seek};

const ID3V1_BYTES: u64 = 128;
const ENHANCED_TAG_BYTES: u64 = 227;
const APE_FOOTER_BYTES: u64 = 32;
const LYRICS3_END_BYTES: u64 = 15;
const ID3V2_FOOTER_BYTES: u64 = 10;

/// The offset where the trailing tags start (`total` without any).
pub(super) fn trailing<R: Read + Seek>(
    src: &mut R,
    start: u64,
    total: u64,
) -> Result<u64, AvError> {
    let mut end = total;
    loop {
        let before = end;
        if let Some(tag) = back(end, start, ID3V1_BYTES)
            && bytes_at(src, tag, 3)? == b"TAG"
        {
            end = tag;
            if let Some(enhanced) = back(end, start, ENHANCED_TAG_BYTES)
                && bytes_at(src, enhanced, 4)? == b"TAG+"
            {
                end = enhanced;
            }
        } else if let Some(footer) = back(end, start, APE_FOOTER_BYTES)
            && bytes_at(src, footer, 8)? == b"APETAGEX"
        {
            let fields = bytes_at(src, footer + 12, 12)?;
            let size = u64::from(u32::from_le_bytes([
                fields[0], fields[1], fields[2], fields[3],
            ]));
            let has_header = fields[11] & 0x80 != 0;
            let whole = size + if has_header { APE_FOOTER_BYTES } else { 0 };
            end = back(end, start, whole).ok_or(AvError::Malformed)?;
        } else if let Some(marker) = back(end, start, 9)
            && bytes_at(src, marker, 9)? == b"LYRICS200"
        {
            let digits_at = marker
                .checked_sub(6)
                .filter(|at| *at >= start)
                .ok_or(AvError::Malformed)?;
            let digits = bytes_at(src, digits_at, 6)?;
            let size = std::str::from_utf8(&digits)
                .ok()
                .and_then(|text| text.parse::<u64>().ok())
                .ok_or(AvError::Malformed)?;
            let begin = back(end, start, size + LYRICS3_END_BYTES).ok_or(AvError::Malformed)?;
            if bytes_at(src, begin, 11)? != b"LYRICSBEGIN" {
                return Err(AvError::Malformed);
            }
            end = begin;
        } else if let Some(footer) = back(end, start, ID3V2_FOOTER_BYTES)
            && bytes_at(src, footer, 3)? == b"3DI"
        {
            let size =
                sniff::synchsafe(&bytes_at(src, footer + 6, 4)?).ok_or(AvError::Malformed)?;
            end = back(end, start, u64::from(size) + 2 * ID3V2_FOOTER_BYTES)
                .ok_or(AvError::Malformed)?;
        }
        if end == before {
            return Ok(end);
        }
    }
}

/// The offset `by` bytes before `end`, if it is not before `start`.
fn back(end: u64, start: u64, by: u64) -> Option<u64> {
    end.checked_sub(by).filter(|at| *at >= start)
}

fn bytes_at<R: Read + Seek>(src: &mut R, at: u64, length: usize) -> Result<Vec<u8>, AvError> {
    stream::seek(src, at)?;
    let mut bytes = vec![0_u8; length];
    stream::read_exact(src, &mut bytes)?;
    Ok(bytes)
}
