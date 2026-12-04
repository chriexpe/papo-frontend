//! Native FLAC trimmed between frames. Only a fixed-block-size stream is cut (every frame but the
//! last holds the same number of samples, and frames are numbered rather than placed by sample),
//! so the grid is one frame.
//!
//! The kept frames are renumbered from zero, each header's CRC-8 and each frame's CRC-16
//! computed again. `STREAMINFO` gets the kept sample count, an unknown smallest and largest frame
//! size (renumbering changes frame lengths) and an unset MD5. The seek table and cue sheet point
//! into audio that changed, so they go; every other metadata block, a leading `ID3v2` tag and
//! trailing tags stay as they were.

use super::{Block, LAST_BLOCK, Layout, SEEKTABLE, STREAMINFO, frames, header_length, layout};
use crate::av_containers::{AvError, UnsupportedMedia, crc, stream, trim::TrimGrid};
use std::io::{BufRead, Seek, Write};

const CUESHEET: u8 = 5;
/// The `STREAMINFO` fields this rewrites: smallest and largest frame size, then the MD5.
const FRAME_SIZES: std::ops::Range<usize> = 4..10;
const MD5: std::ops::Range<usize> = 18..34;
/// A frame header's fixed part before the coded number: sync, sizes, channels and depth.
const FIXED_HEADER_BYTES: usize = 4;

/// The stream as `STREAMINFO` and the frames describe it.
struct Stream {
    layout: Layout,
    info: [u8; 34],
    /// Samples in every frame but the last.
    block_samples: u32,
    rate_hz: u32,
    total_samples: u64,
    frames: Vec<super::Frame>,
}

/// Reads the stream and proves it can be cut on a fixed grid: one block size, frames numbered
/// 0, 1, 2… in order, the last no longer than the others, and `STREAMINFO`'s count (when known)
/// equal to the frames' sum.
fn stream<R: BufRead + Seek>(src: &mut R) -> Result<Stream, AvError> {
    let layout = layout(src)?;
    let info_block = layout.blocks[0];
    let mut info = [0_u8; 34];
    stream::seek(src, info_block.at)?;
    stream::read_exact(src, &mut info)?;
    let smallest = u16::from_be_bytes([info[0], info[1]]);
    let largest = u16::from_be_bytes([info[2], info[3]]);
    let rate_hz = u32::from(info[10]) << 12 | u32::from(info[11]) << 4 | u32::from(info[12]) >> 4;
    let declared = u64::from(info[13] & 0x0F) << 32
        | u64::from(u32::from_be_bytes([info[14], info[15], info[16], info[17]]));
    // One block size, and one STREAMINFO: the one this rewrites.
    let streaminfos = layout
        .blocks
        .iter()
        .filter(|block| block.kind == STREAMINFO)
        .count();
    if smallest != largest || streaminfos != 1 {
        return Err(AvError::Unsupported(UnsupportedMedia::Trim));
    }
    stream::seek(src, layout.audio_start)?;
    let frames = frames(src, layout.audio_start, layout.audio_end)?;
    let mut total_samples = 0_u64;
    for (index, frame) in frames.iter().enumerate() {
        stream::seek(src, frame.at)?;
        let mut header = [0_u8; 16];
        let read = stream::read_up_to(src, &mut header)?;
        let (number, samples) = numbered(&header[..read])?;
        let last = index + 1 == frames.len();
        let fits = if last {
            samples <= u32::from(largest)
        } else {
            samples == u32::from(largest)
        };
        if number != index as u64 || !fits {
            return Err(AvError::Unsupported(UnsupportedMedia::Trim));
        }
        total_samples += u64::from(samples);
    }
    if declared != 0 && declared != total_samples {
        return Err(AvError::Unsupported(UnsupportedMedia::Trim));
    }
    Ok(Stream {
        layout,
        info,
        block_samples: u32::from(largest),
        rate_hz,
        total_samples,
        frames,
    })
}

/// A fixed-block-size frame's number and its samples, from its header.
fn numbered(header: &[u8]) -> Result<(u64, u32), AvError> {
    let length = header_length(header).ok_or(AvError::Malformed)?;
    if header[1] & 0x01 != 0 {
        // Variable block size: frames are placed by sample, not numbered.
        return Err(AvError::Unsupported(UnsupportedMedia::Trim));
    }
    let (number, number_bytes) = coded_number(&header[FIXED_HEADER_BYTES..length])?;
    let after = FIXED_HEADER_BYTES + number_bytes;
    let samples = match header[2] >> 4 {
        1 => 192,
        code @ 2..=5 => 576 << (code - 2),
        6 => u32::from(header[after]) + 1,
        7 => u32::from(u16::from_be_bytes([header[after], header[after + 1]])) + 1,
        code => 256 << (code - 8),
    };
    Ok((number, samples))
}

/// FLAC's coded number (UTF-8's scheme, up to 36 bits) and its length in bytes.
fn coded_number(bytes: &[u8]) -> Result<(u64, usize), AvError> {
    let first = *bytes.first().ok_or(AvError::Malformed)?;
    let (length, mut value) = match first {
        byte if byte & 0x80 == 0 => (1, u64::from(byte)),
        byte if byte & 0xE0 == 0xC0 => (2, u64::from(byte & 0x1F)),
        byte if byte & 0xF0 == 0xE0 => (3, u64::from(byte & 0x0F)),
        byte if byte & 0xF8 == 0xF0 => (4, u64::from(byte & 0x07)),
        byte if byte & 0xFC == 0xF8 => (5, u64::from(byte & 0x03)),
        byte if byte & 0xFE == 0xFC => (6, u64::from(byte & 0x01)),
        0xFE => (7, 0),
        _ => return Err(AvError::Malformed),
    };
    for &byte in bytes.get(1..length).ok_or(AvError::Malformed)? {
        value = value << 6 | u64::from(byte & 0x3F);
    }
    Ok((value, length))
}

/// `value` in FLAC's coded-number form.
fn encode_number(value: u64) -> Vec<u8> {
    if value < 0x80 {
        return vec![u8::try_from(value).unwrap_or(0)];
    }
    // Bytes after the first carry six bits each; the first carries what is left.
    let mut continuation = 1;
    while continuation < 6 && value >> (6 * continuation) >= 1 << (6 - continuation) {
        continuation += 1;
    }
    let mut bytes = Vec::with_capacity(continuation + 1);
    let marker = !(0xFF_u8 >> (continuation + 1));
    let high = u8::try_from(value >> (6 * continuation)).unwrap_or(0);
    bytes.push(marker | high);
    for shift in (0..continuation).rev() {
        bytes.push(0x80 | u8::try_from(value >> (6 * shift) & 0x3F).unwrap_or(0));
    }
    bytes
}

pub(in crate::av_containers) fn grid<R: BufRead + Seek>(
    src: &mut R,
) -> Result<Option<TrimGrid>, AvError> {
    let stream = stream(src)?;
    Ok(TrimGrid::new(
        stream.rate_hz,
        stream.total_samples,
        stream.block_samples,
        0,
    ))
}

pub(in crate::av_containers) fn trim<R: BufRead + Seek>(
    src: &mut R,
    out: &mut dyn Write,
    (start, end): (u64, u64),
) -> Result<(), AvError> {
    let total = stream::length(src)?;
    let stream = stream(src)?;
    let block = u64::from(stream.block_samples);
    let first = usize::try_from(start / block).map_err(|_| AvError::Malformed)?;
    let last = usize::try_from(end.div_ceil(block))
        .map_err(|_| AvError::Malformed)?
        .min(stream.frames.len());
    let kept_frames = stream.frames.get(first..last).ok_or(AvError::Empty)?;
    stream::copy_range(src, out, 0, stream.layout.marker)?;
    stream::write_all(out, b"fLaC")?;
    let blocks: Vec<&Block> = stream
        .layout
        .blocks
        .iter()
        .filter(|block| !matches!(block.kind, SEEKTABLE | CUESHEET))
        .collect();
    for (index, block) in blocks.iter().enumerate() {
        let flag = if index + 1 == blocks.len() {
            LAST_BLOCK
        } else {
            0
        };
        let length = u32::try_from(block.length).map_err(|_| AvError::Malformed)?;
        let [_, high, middle, low] = length.to_be_bytes();
        stream::write_all(out, &[block.kind | flag, high, middle, low])?;
        if block.kind == STREAMINFO {
            stream::write_all(out, &stream_info(stream.info, end - start))?;
        } else {
            stream::copy_range(src, out, block.at, block.at + block.length)?;
        }
    }
    for (number, frame) in kept_frames.iter().enumerate() {
        stream::seek(src, frame.at)?;
        let length = usize::try_from(frame.length).map_err(|_| AvError::Malformed)?;
        let mut bytes = vec![0_u8; length];
        stream::read_exact(src, &mut bytes)?;
        stream::write_all(out, &renumbered(&bytes, number as u64)?)?;
    }
    stream::seek(src, stream.layout.audio_end)?;
    stream::copy_exact(src, out, total - stream.layout.audio_end)
}

/// `STREAMINFO` for the kept samples.
fn stream_info(mut info: [u8; 34], samples: u64) -> [u8; 34] {
    info[FRAME_SIZES].fill(0);
    info[MD5].fill(0);
    info[13] = (info[13] & 0xF0) | u8::try_from(samples >> 32 & 0x0F).unwrap_or(0);
    info[14..18].copy_from_slice(
        &u32::try_from(samples & 0xFFFF_FFFF)
            .unwrap_or(0)
            .to_be_bytes(),
    );
    info
}

/// A frame with its number replaced and both checksums computed again.
fn renumbered(frame: &[u8], number: u64) -> Result<Vec<u8>, AvError> {
    let header_bytes = header_length(frame).ok_or(AvError::Malformed)?;
    let (_, number_bytes) = coded_number(&frame[FIXED_HEADER_BYTES..header_bytes])?;
    let body_end = frame.len().checked_sub(2).ok_or(AvError::Malformed)?;
    let body = frame
        .get(header_bytes..body_end)
        .ok_or(AvError::Malformed)?;
    let mut out = Vec::with_capacity(frame.len() + 6);
    out.extend_from_slice(&frame[..FIXED_HEADER_BYTES]);
    out.extend_from_slice(&encode_number(number));
    out.extend_from_slice(&frame[FIXED_HEADER_BYTES + number_bytes..header_bytes - 1]);
    out.push(crc::flac8(&out));
    out.extend_from_slice(body);
    let sum = crc::flac16(&out);
    out.extend_from_slice(&sum.to_be_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    //! The coded number both ways.

    use super::*;

    #[test]
    fn a_coded_number_reads_back_as_written() {
        for value in [
            0, 1, 0x7F, 0x80, 0x7FF, 0x800, 0xFFFF, 0x1_0000, 0x1F_FFFF, 0x3FF_FFFF,
        ] {
            let bytes = encode_number(value);
            assert_eq!(coded_number(&bytes), Ok((value, bytes.len())), "{value:#x}");
        }
        assert_eq!(encode_number(0x80), [0xC2, 0x80]);
        assert_eq!(encode_number(0x800), [0xE0, 0xA0, 0x80]);
    }
}
