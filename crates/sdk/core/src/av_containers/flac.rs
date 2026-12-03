//! Native FLAC keep-list: `STREAMINFO` and `SEEKTABLE`, then the frames, and nothing else.
//!
//! `VORBIS_COMMENT`, `PICTURE`, `APPLICATION`, `CUESHEET` and `PADDING` go, as do a leading
//! `ID3v2` tag and trailing tags (`tags`). The last kept block carries the last-block flag.
//! Frames have no length field, so the walk finds each one's end where the next frame header
//! (sync code and a valid CRC-8) begins and the frame's own CRC-16 comes to zero; the last frame
//! must end exactly where the file (or its trailing tags) does. Frames are copied unchanged, so a
//! seek table's offsets (counted from the first frame) stay right. A frame is recognised by its
//! header and checksums, not decoded: bytes crafted to carry a valid sync, header and CRC-16
//! would pass as a frame.

use super::{AvError, Walked, crc, sniff, stream, tags};
use std::io::{BufRead, Read, Seek, Write};

const STREAMINFO: u8 = 0;
const SEEKTABLE: u8 = 3;
const STREAMINFO_BYTES: u64 = 34;
const LAST_BLOCK: u8 = 0x80;
/// A seek point.
const SEEK_POINT_BYTES: u64 = 18;
const MAX_BLOCKS: usize = 1024;
/// The longest frame header: sync and fields (4), a 7-byte number, 16-bit block size and sample
/// rate, CRC-8.
const MAX_HEADER_BYTES: usize = 16;
/// The smallest frame: a header, one subframe header byte and the CRC-16.
const MIN_FRAME_BYTES: u64 = 6 + 1 + 2;
const WINDOW_BYTES: usize = 64 * 1024;

/// One metadata block: its type, where its body starts and its length.
#[derive(Clone, Copy, Debug)]
struct Block {
    kind: u8,
    last: bool,
    at: u64,
    length: u64,
}

/// One audio frame: where it starts and its length in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Frame {
    pub(super) at: u64,
    pub(super) length: u64,
}

struct Layout {
    blocks: Vec<Block>,
    audio_start: u64,
    audio_end: u64,
    clean: bool,
}

fn layout<R: BufRead + Seek>(src: &mut R) -> Result<Layout, AvError> {
    let total = stream::length(src)?;
    stream::rewind(src)?;
    let mut head = [0_u8; 10];
    let read = stream::read_up_to(src, &mut head)?;
    let marker = sniff::id3v2_length(&head[..read]).unwrap_or(0);
    stream::seek(src, marker)?;
    let mut magic = [0_u8; 4];
    stream::read_exact(src, &mut magic)?;
    if &magic != b"fLaC" {
        return Err(AvError::Malformed);
    }
    let blocks = blocks(src, marker + 4, total)?;
    let audio_start = blocks
        .last()
        .map_or(marker + 4, |block| block.at + block.length);
    let audio_end = tags::trailing(src, audio_start, total)?;
    let stream_info = blocks.first().ok_or(AvError::Malformed)?;
    let tables_whole = blocks
        .iter()
        .filter(|block| block.kind == SEEKTABLE)
        .all(|block| block.length % SEEK_POINT_BYTES == 0);
    if !tables_whole {
        return Err(AvError::Malformed);
    }
    if stream_info.kind != STREAMINFO || stream_info.length != STREAMINFO_BYTES {
        return Err(AvError::Malformed);
    }
    stream::seek(src, audio_start)?;
    frames(src, audio_start, audio_end)?;
    let kept_only = blocks
        .iter()
        .enumerate()
        .all(|(index, block)| match block.kind {
            STREAMINFO => index == 0,
            SEEKTABLE => index == 1,
            _ => false,
        });
    Ok(Layout {
        clean: marker == 0 && kept_only && audio_end == total,
        blocks,
        audio_start,
        audio_end,
    })
}

/// The metadata blocks from `at` up to and including the one flagged last.
fn blocks<R: Read + Seek>(src: &mut R, mut at: u64, total: u64) -> Result<Vec<Block>, AvError> {
    let mut blocks = Vec::new();
    loop {
        if blocks.len() >= MAX_BLOCKS {
            return Err(AvError::Malformed);
        }
        stream::seek(src, at)?;
        let mut head = [0_u8; 4];
        stream::read_exact(src, &mut head)?;
        let kind = head[0] & !LAST_BLOCK;
        if kind == 127 {
            return Err(AvError::Malformed);
        }
        let block = Block {
            kind,
            last: head[0] & LAST_BLOCK != 0,
            at: at + 4,
            length: u64::from(u32::from_be_bytes([0, head[1], head[2], head[3]])),
        };
        at = block.at + block.length;
        if at > total {
            return Err(AvError::Malformed);
        }
        blocks.push(block);
        if block.last {
            return Ok(blocks);
        }
    }
}

/// A frame header's length in bytes (CRC-8 included), when `bytes` starts a valid one.
pub(super) fn header_length(bytes: &[u8]) -> Option<usize> {
    let [sync, second, sizes, fields, ..] = *bytes else {
        return None;
    };
    if sync != 0xFF || second & 0xFE != 0xF8 || fields & 0x01 != 0 {
        return None;
    }
    let block_code = sizes >> 4;
    let rate_code = sizes & 0x0F;
    let channels = fields >> 4;
    let depth = (fields >> 1) & 0x07;
    if block_code == 0 || rate_code == 15 || channels > 10 || depth == 3 {
        return None;
    }
    let number_bytes = match bytes[4] {
        byte if byte & 0x80 == 0 => 1,
        byte if byte & 0xE0 == 0xC0 => 2,
        byte if byte & 0xF0 == 0xE0 => 3,
        byte if byte & 0xF8 == 0xF0 => 4,
        byte if byte & 0xFC == 0xF8 => 5,
        byte if byte & 0xFE == 0xFC => 6,
        0xFE => 7,
        _ => return None,
    };
    let continuation = bytes.get(5..4 + number_bytes)?;
    if continuation.iter().any(|byte| byte & 0xC0 != 0x80) {
        return None;
    }
    let block_bytes = match block_code {
        6 => 1,
        7 => 2,
        _ => 0,
    };
    let rate_bytes = match rate_code {
        12 => 1,
        13 | 14 => 2,
        _ => 0,
    };
    let length = 4 + number_bytes + block_bytes + rate_bytes;
    let crc = *bytes.get(length)?;
    (crc::flac8(&bytes[..length]) == crc).then_some(length + 1)
}

/// A read-ahead window over the frames, so a header can be examined at any position the scan
/// reaches without seeking back.
struct Window<'a, R> {
    src: &'a mut R,
    buffer: Vec<u8>,
    /// File offset of `buffer[0]`.
    base: u64,
    /// Bytes of the source still unread past the buffer.
    unread: u64,
}

impl<R: Read> Window<'_, R> {
    /// The bytes from `at` (up to `MAX_HEADER_BYTES`, fewer near the end), reading ahead when
    /// needed. `at` never goes backwards past bytes the scan has left.
    fn at(&mut self, at: u64) -> Result<&[u8], AvError> {
        let offset = usize::try_from(at - self.base).map_err(|_| AvError::Malformed)?;
        if offset + MAX_HEADER_BYTES > self.buffer.len() && self.unread > 0 {
            self.buffer.drain(..offset);
            self.base = at;
            let want =
                usize::try_from(self.unread.min(WINDOW_BYTES as u64)).unwrap_or(WINDOW_BYTES);
            let start = self.buffer.len();
            self.buffer.resize(start + want, 0);
            stream::read_exact(self.src, &mut self.buffer[start..])?;
            self.unread -= want as u64;
            return Ok(&self.buffer[..]);
        }
        Ok(&self.buffer[offset.min(self.buffer.len())..])
    }
}

/// The frames from `start` to `end` (the source positioned at `start`): each ends where its
/// CRC-16 comes to zero and the next valid header starts, the last exactly at `end`.
pub(super) fn frames<R: Read>(src: &mut R, start: u64, end: u64) -> Result<Vec<Frame>, AvError> {
    let mut window = Window {
        src,
        buffer: Vec::with_capacity(WINDOW_BYTES + MAX_HEADER_BYTES),
        base: start,
        unread: end - start,
    };
    if header_length(window.at(start)?).is_none() {
        return Err(if start == end {
            AvError::Empty
        } else {
            AvError::Malformed
        });
    }
    let blocking = window.at(start)?[1] & 0x01;
    let mut frames = Vec::new();
    let mut frame_start = start;
    let mut sum = 0_u16;
    let mut at = start;
    while at < end {
        let bytes = window.at(at)?;
        if at >= frame_start + MIN_FRAME_BYTES
            && sum == 0
            && bytes[0] == 0xFF
            && header_length(bytes).is_some()
        {
            if bytes[1] & 0x01 != blocking {
                return Err(AvError::Malformed);
            }
            frames.push(Frame {
                at: frame_start,
                length: at - frame_start,
            });
            frame_start = at;
        }
        sum = crc::flac16_step(sum, bytes[0]);
        at += 1;
    }
    if sum != 0 || end - frame_start < MIN_FRAME_BYTES {
        return Err(AvError::Malformed);
    }
    frames.push(Frame {
        at: frame_start,
        length: end - frame_start,
    });
    Ok(frames)
}

pub(super) fn walk<R: BufRead + Seek>(src: &mut R) -> Result<Walked, AvError> {
    Ok(Walked {
        clean: layout(src)?.clean,
    })
}

pub(super) fn clean<R: BufRead + Seek>(src: &mut R, out: &mut dyn Write) -> Result<(), AvError> {
    let layout = layout(src)?;
    let kept: Vec<&Block> = layout
        .blocks
        .iter()
        .filter(|block| matches!(block.kind, STREAMINFO | SEEKTABLE))
        .take(2)
        .collect();
    stream::write_all(out, b"fLaC")?;
    for (index, block) in kept.iter().enumerate() {
        let flag = if index + 1 == kept.len() {
            LAST_BLOCK
        } else {
            0
        };
        let length = u32::try_from(block.length).map_err(|_| AvError::Malformed)?;
        let [_, high, middle, low] = length.to_be_bytes();
        stream::write_all(out, &[block.kind | flag, high, middle, low])?;
        stream::copy_range(src, out, block.at, block.at + block.length)?;
    }
    stream::copy_range(src, out, layout.audio_start, layout.audio_end)
}

#[cfg(test)]
pub(super) mod tests {
    //! Blocks, tags and frame boundaries on synthetic FLAC files whose frames carry valid
    //! checksums but no real audio.

    use super::*;
    use std::io::Cursor;

    const SECRET: &[u8] = b"GPS-SECRET-48.8584N";

    pub(crate) fn block(kind: u8, last: bool, body: &[u8]) -> Vec<u8> {
        let length = u32::try_from(body.len()).unwrap().to_be_bytes();
        let mut bytes = vec![kind | if last { LAST_BLOCK } else { 0 }];
        bytes.extend_from_slice(&length[1..]);
        bytes.extend_from_slice(body);
        bytes
    }

    pub(crate) fn stream_info() -> Vec<u8> {
        let mut body = vec![0x10, 0x00, 0x10, 0x00]; // block sizes 4096
        body.extend_from_slice(&[0; 6]); // frame sizes unknown
        // 44.1 kHz, mono, 16 bits, no total.
        body.extend_from_slice(&[0x0A, 0xC4, 0x40, 0xF0, 0, 0, 0, 0]);
        body.extend_from_slice(&[0; 16]);
        body
    }

    /// A fixed-blocksize frame numbered `number` (< 128) whose body is `fill` bytes of `filler`.
    pub(crate) fn frame(number: u8, filler: u8, fill: usize) -> Vec<u8> {
        // 4096 samples (code 12), 44.1 kHz (9), mono (0), 16 bits (4).
        let mut bytes = vec![0xFF, 0xF8, 0xC9, 0x08, number];
        bytes.push(crc::flac8(&bytes));
        bytes.extend(std::iter::repeat_n(filler, fill));
        let sum = crc::flac16(&bytes);
        bytes.extend_from_slice(&sum.to_be_bytes());
        bytes
    }

    fn frames_bytes() -> Vec<u8> {
        [frame(0, 1, 50), frame(1, 2, 70), frame(2, 0xFF, 40)].concat()
    }

    fn file(blocks: &[Vec<u8>]) -> Vec<u8> {
        [b"fLaC".to_vec(), blocks.concat(), frames_bytes()].concat()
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
    fn frame_headers_are_checked_with_their_crc8() {
        let good = frame(3, 0, 10);
        assert_eq!(header_length(&good), Some(6));
        let mut bad = good.clone();
        bad[5] ^= 1;
        assert_eq!(header_length(&bad), None);
    }

    #[test]
    fn comments_pictures_padding_and_tags_go_and_the_frames_stay() {
        let mut comment = b"\x05\0\0\0vend\x01\0\0\0".to_vec();
        comment.extend_from_slice(&u32::try_from(SECRET.len()).unwrap().to_le_bytes());
        comment.extend_from_slice(SECRET);
        let mut tagged = b"ID3\x04\0\0\0\0\0\x13".to_vec();
        tagged.extend_from_slice(SECRET);
        tagged.extend(file(&[
            block(STREAMINFO, false, &stream_info()),
            block(4, false, &comment),
            block(SEEKTABLE, false, &[0; 18]),
            block(6, false, SECRET),
            block(1, true, &[0; 64]),
        ]));
        let mut id3v1 = b"TAG".to_vec();
        id3v1.extend_from_slice(SECRET);
        id3v1.resize(128, 0);
        tagged.extend(id3v1);
        assert!(!walked(&tagged).unwrap().clean);
        let out = cleaned(&tagged).unwrap();
        let expected = file(&[
            block(STREAMINFO, false, &stream_info()),
            block(SEEKTABLE, true, &[0; 18]),
        ]);
        assert_eq!(out, expected);
        assert!(walked(&out).unwrap().clean);
    }

    #[test]
    fn a_lone_stream_info_becomes_the_last_block() {
        let source = file(&[
            block(STREAMINFO, false, &stream_info()),
            block(1, true, &[0; 8]),
        ]);
        let out = cleaned(&source).unwrap();
        assert_eq!(out, file(&[block(STREAMINFO, true, &stream_info())]));
    }

    #[test]
    fn frame_boundaries_follow_the_checksums() {
        let bytes = frames_bytes();
        let end = u64::try_from(bytes.len()).unwrap();
        let found = frames(&mut Cursor::new(bytes), 0, end).unwrap();
        let lengths: Vec<u64> = found.iter().map(|frame| frame.length).collect();
        assert_eq!(lengths, vec![58, 78, 48]);
    }

    #[test]
    fn damaged_or_padded_frames_are_refused() {
        let mut damaged = file(&[block(STREAMINFO, true, &stream_info())]);
        let last = damaged.len() - 10;
        damaged[last] ^= 0x40;
        assert_eq!(cleaned(&damaged), Err(AvError::Malformed));
        let mut trailing = file(&[block(STREAMINFO, true, &stream_info())]);
        trailing.extend_from_slice(SECRET);
        assert_eq!(cleaned(&trailing), Err(AvError::Malformed));
        let no_frames = [b"fLaC".to_vec(), block(STREAMINFO, true, &stream_info())].concat();
        assert_eq!(cleaned(&no_frames), Err(AvError::Empty));
    }
}
