//! MPEG audio (MP3) keep-list: the frames, from the first to the last, and nothing around them.
//!
//! Leading `ID3v2` tags and trailing `ID3v1` (with its enhanced `TAG+` block), `APEv2`,
//! `Lyrics3` v2 and appended `ID3v2` tags go. The frames are walked header by header, so junk
//! between them is refused rather than copied. Free-format bitrates are refused.
//!
//! Kept, and recorded as a limitation: the Xing/Info frame's LAME extension, which carries the
//! encoder's name and version beside the gapless delay and padding the player needs; it is an
//! ordinary frame of the stream.

use super::{AvError, Walked, sniff, stream, tags};
use std::io::{BufRead, Read, Seek, Write};

/// Most leading tags looked past (several `ID3v2` tags can follow one another).
const MAX_LEADING_TAGS: usize = 8;

/// A frame header's stream-wide fields: they may not change between frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stream {
    version: u8,
    layer: u8,
    sample_rate: u32,
}

/// The length in bytes of the frame whose header starts `head`, when it is a valid MPEG audio
/// frame header.
pub(super) fn frame_length(head: &[u8]) -> Option<u64> {
    header(head).map(|(_, length)| length)
}

fn header(head: &[u8]) -> Option<(Stream, u64)> {
    let [first, second, third, fourth] = *head.get(..4)? else {
        return None;
    };
    if first != 0xFF || second & 0xE0 != 0xE0 || fourth & 0x03 == 0x02 {
        return None;
    }
    let version = (second >> 3) & 0x03;
    let layer = (second >> 1) & 0x03;
    let bitrate_index = usize::from(third >> 4);
    let rate_index = usize::from((third >> 2) & 0x03);
    let padding = u64::from((third >> 1) & 0x01);
    if version == 1 || layer == 0 || bitrate_index == 0 || bitrate_index == 15 || rate_index == 3 {
        return None;
    }
    let mpeg1 = version == 3;
    let kbps = match (mpeg1, layer) {
        (true, 3) => [
            32_u32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448,
        ],
        (true, 2) => [
            32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384,
        ],
        (true, _) => [
            32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ],
        (false, 3) => [
            32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256,
        ],
        (false, _) => [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
    }[bitrate_index - 1];
    let base_rate: u32 = [44_100, 48_000, 32_000][rate_index];
    let sample_rate = match version {
        3 => base_rate,
        2 => base_rate / 2,
        _ => base_rate / 4,
    };
    let bits_per_second = u64::from(kbps) * 1000;
    let rate = u64::from(sample_rate);
    let length = match layer {
        // Layer I: 384 samples in 4-byte slots.
        3 => (12 * bits_per_second / rate + padding) * 4,
        // Layer III outside MPEG-1 has 576 samples a frame.
        1 if !mpeg1 => 72 * bits_per_second / rate + padding,
        _ => 144 * bits_per_second / rate + padding,
    };
    let stream = Stream {
        version,
        layer,
        sample_rate,
    };
    Some((stream, length))
}

/// Where the frames are, and what surrounds them.
struct Layout {
    start: u64,
    end: u64,
    clean: bool,
}

fn layout<R: BufRead + Seek>(src: &mut R) -> Result<Layout, AvError> {
    let total = stream::length(src)?;
    let start = leading_tags(src, total)?;
    let end = tags::trailing(src, start, total)?;
    stream::seek(src, start)?;
    walk_frames(src, start, end)?;
    Ok(Layout {
        start,
        end,
        clean: start == 0 && end == total,
    })
}

/// The offset after the leading `ID3v2` tags.
fn leading_tags<R: Read + Seek>(src: &mut R, total: u64) -> Result<u64, AvError> {
    let mut at = 0;
    for _ in 0..MAX_LEADING_TAGS {
        stream::seek(src, at)?;
        let mut head = [0_u8; 10];
        let read = stream::read_up_to(src, &mut head)?;
        let Some(length) = sniff::id3v2_length(&head[..read]) else {
            return Ok(at);
        };
        at = at
            .checked_add(length)
            .filter(|at| *at <= total)
            .ok_or(AvError::Malformed)?;
    }
    Err(AvError::Malformed)
}

/// Walks the frames from the current position (`start`) to `end`, reading sequentially. Every
/// frame shares the first one's version, layer and sample rate and ends by `end`: a last frame
/// cut short is refused, since what follows its header could be anything.
fn walk_frames<R: BufRead>(src: &mut R, start: u64, end: u64) -> Result<(), AvError> {
    let mut at = start;
    let mut first: Option<Stream> = None;
    while at < end {
        if end - at < 4 {
            return Err(AvError::Malformed);
        }
        let mut head = [0_u8; 4];
        stream::read_exact(src, &mut head)?;
        let (stream_fields, length) = header(&head).ok_or(AvError::Malformed)?;
        if *first.get_or_insert(stream_fields) != stream_fields || length > end - at {
            return Err(AvError::Malformed);
        }
        std::io::copy(&mut src.take(length - 4), &mut std::io::sink())
            .map_err(|error| stream::source_error(&error))?;
        at += length;
    }
    if first.is_none() {
        return Err(AvError::Empty);
    }
    Ok(())
}

pub(super) fn walk<R: BufRead + Seek>(src: &mut R) -> Result<Walked, AvError> {
    Ok(Walked {
        clean: layout(src)?.clean,
    })
}

pub(super) fn clean<R: BufRead + Seek>(src: &mut R, out: &mut dyn Write) -> Result<(), AvError> {
    let layout = layout(src)?;
    stream::copy_range(src, out, layout.start, layout.end)
}

#[cfg(test)]
mod tests {
    //! Tags around synthetic MPEG-1 layer III frames.

    use super::*;
    use std::io::Cursor;

    const SECRET: &[u8] = b"GPS-SECRET-48.8584N";

    /// 128 kbit/s, 44.1 kHz, no padding: 417 bytes; the body is `fill`.
    fn frame(fill: u8) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xFB, 0x90, 0x64];
        bytes.resize(417, fill);
        bytes
    }

    fn frames() -> Vec<u8> {
        [frame(1), frame(2), frame(3)].concat()
    }

    fn id3v2(body: &[u8]) -> Vec<u8> {
        let size = u32::try_from(body.len()).unwrap();
        let mut tag = b"ID3\x04\0\0".to_vec();
        tag.extend(
            (0..4)
                .rev()
                .map(|shift| u8::try_from((size >> (7 * shift)) & 0x7F).unwrap()),
        );
        tag.extend_from_slice(body);
        tag
    }

    fn id3v1() -> Vec<u8> {
        let mut tag = b"TAG".to_vec();
        tag.extend_from_slice(SECRET);
        tag.resize(128, b' ');
        tag
    }

    fn ape() -> Vec<u8> {
        let items = [SECRET, b"\0"].concat();
        let size = u32::try_from(items.len() + 32).unwrap();
        let mut footer = b"APETAGEX".to_vec();
        footer.extend_from_slice(&2000_u32.to_le_bytes());
        footer.extend_from_slice(&size.to_le_bytes());
        footer.extend_from_slice(&1_u32.to_le_bytes());
        footer.extend_from_slice(&0_u32.to_le_bytes());
        footer.extend_from_slice(&[0; 8]);
        [items, footer].concat()
    }

    fn lyrics3() -> Vec<u8> {
        let body = [b"LYRICSBEGIN".as_slice(), b"IND0000210", SECRET].concat();
        let size = format!("{:06}", body.len());
        [body, size.into_bytes(), b"LYRICS200".to_vec()].concat()
    }

    fn cleaned(file: &[u8]) -> Result<Vec<u8>, AvError> {
        let mut out = Vec::new();
        clean(&mut Cursor::new(file.to_vec()), &mut out)?;
        Ok(out)
    }

    fn walked(file: &[u8]) -> Result<Walked, AvError> {
        walk(&mut Cursor::new(file.to_vec()))
    }

    #[test]
    fn frame_lengths_follow_the_tables() {
        assert_eq!(frame_length(&[0xFF, 0xFB, 0x90, 0x64]), Some(417));
        // Padded.
        assert_eq!(frame_length(&[0xFF, 0xFB, 0x92, 0x64]), Some(418));
        // MPEG-2 layer III, 64 kbit/s, 22.05 kHz: 72 × 64000 / 22050 = 208.
        assert_eq!(frame_length(&[0xFF, 0xF3, 0x80, 0xC4]), Some(208));
        // Free format and the reserved values.
        assert_eq!(frame_length(&[0xFF, 0xFB, 0x00, 0x64]), None);
        assert_eq!(frame_length(&[0xFF, 0xFB, 0xF0, 0x64]), None);
        assert_eq!(frame_length(&[0xFF, 0xFB, 0x9C, 0x64]), None);
    }

    #[test]
    fn every_kind_of_tag_goes_and_the_frames_stay() {
        let file = [id3v2(SECRET), frames(), lyrics3(), ape(), id3v1()].concat();
        assert!(!walked(&file).unwrap().clean);
        let out = cleaned(&file).unwrap();
        assert_eq!(out, frames());
        assert!(walked(&out).unwrap().clean);
    }

    #[test]
    fn an_appended_id3v2_with_a_footer_goes() {
        let mut tag = id3v2(SECRET);
        tag[5] = 0x10;
        let mut footer = tag[..10].to_vec();
        footer[..3].copy_from_slice(b"3DI");
        let file = [frames(), tag, footer].concat();
        assert_eq!(cleaned(&file).unwrap(), frames());
    }

    #[test]
    fn junk_between_frames_or_no_frames_is_refused() {
        let junk = [frame(1), SECRET.to_vec(), frame(2)].concat();
        assert_eq!(cleaned(&junk), Err(AvError::Malformed));
        assert_eq!(cleaned(&id3v2(SECRET)), Err(AvError::Empty));
        let mixed_rate = [frame(1), {
            let mut other = frame(2);
            other[2] = 0x94;
            other
        }]
        .concat();
        assert_eq!(cleaned(&mixed_rate), Err(AvError::Malformed));
    }

    #[test]
    fn a_last_frame_cut_short_is_refused() {
        let mut file = frames();
        file.truncate(file.len() - 100);
        assert_eq!(cleaned(&file), Err(AvError::Malformed));
        // Whatever follows a cut-short frame is never copied.
        let mut tagged = frames();
        tagged.truncate(tagged.len() - 300);
        tagged.extend_from_slice(b"LYRICSBEGIN");
        tagged.extend_from_slice(SECRET);
        tagged.extend(id3v1());
        assert_eq!(cleaned(&tagged), Err(AvError::Malformed));
    }

    #[test]
    fn a_short_file_ending_in_a_lyrics_marker_is_refused_without_panicking() {
        let file = [&[0xFF, 0xFB, 0x90, 0x64][..], b"LYRICS200"].concat();
        assert_eq!(cleaned(&file), Err(AvError::Malformed));
    }
}
