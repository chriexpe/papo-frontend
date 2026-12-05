//! WAV trimmed between samples: the `data` chunk keeps the chosen sample frames, `fact` (when
//! there is one) their count, and every other chunk stays as it was, in its place, with whatever
//! follows the RIFF form. Only PCM and float samples (plain or `WAVE_FORMAT_EXTENSIBLE`) are cut:
//! a compressed format's blocks hold many samples each.

use super::{EXTENSIBLE, FACT_BYTES, FLOAT, Layout, PCM, layout};
use crate::av_containers::{AvError, UnsupportedMedia, stream, trim::TrimGrid};
use crate::riff::Chunk;
use std::io::{BufRead, Seek, Write};

/// What cutting needs from the format: the sample rate and the bytes of one sample frame (all
/// channels).
struct Samples {
    rate_hz: u32,
    frame_bytes: u64,
}

fn samples<R: BufRead + Seek>(src: &mut R, layout: &Layout) -> Result<Samples, AvError> {
    stream::seek(src, layout.format.at)?;
    let mut format = [0_u8; 40];
    let read = usize::try_from(layout.format.length.min(40)).unwrap_or(16);
    stream::read_exact(src, &mut format[..read])?;
    let mut tag = u16::from_le_bytes([format[0], format[1]]);
    if tag == EXTENSIBLE {
        // The sub-format GUID starts with the format tag it stands for.
        if read < 40 {
            return Err(AvError::Malformed);
        }
        tag = u16::from_le_bytes([format[24], format[25]]);
    }
    if !matches!(tag, PCM | FLOAT) {
        return Err(AvError::Unsupported(UnsupportedMedia::Trim));
    }
    Ok(Samples {
        rate_hz: u32::from_le_bytes([format[4], format[5], format[6], format[7]]),
        frame_bytes: u64::from(u16::from_le_bytes([format[12], format[13]])),
    })
}

pub(in crate::av_containers) fn grid<R: BufRead + Seek>(
    src: &mut R,
) -> Result<Option<TrimGrid>, AvError> {
    let layout = layout(src)?;
    let samples = samples(src, &layout)?;
    Ok(TrimGrid::new(
        samples.rate_hz,
        layout.data.length / samples.frame_bytes,
        1,
        0,
    ))
}

pub(in crate::av_containers) fn trim<R: BufRead + Seek>(
    src: &mut R,
    out: &mut dyn Write,
    (start, end): (u64, u64),
) -> Result<(), AvError> {
    let total = stream::length(src)?;
    let layout = layout(src)?;
    let samples = samples(src, &layout)?;
    let kept_bytes = (end - start) * samples.frame_bytes;
    let from = layout.data.at + start * samples.frame_bytes;
    let data = Chunk {
        kind: *b"data",
        at: from,
        length: kept_bytes,
    };
    let chunks: Vec<Chunk> = layout
        .chunks
        .iter()
        .map(|chunk| if chunk.kind == *b"data" { data } else { *chunk })
        .collect();
    let form_bytes = 4 + chunks.iter().map(|chunk| 8 + chunk.padded()).sum::<u64>();
    stream::write_all(out, b"RIFF")?;
    stream::write_all(out, &as_u32(form_bytes)?.to_le_bytes())?;
    stream::write_all(out, b"WAVE")?;
    for chunk in &chunks {
        stream::write_all(out, &chunk.kind)?;
        stream::write_all(out, &as_u32(chunk.length)?.to_le_bytes())?;
        if chunk.kind == *b"fact" && chunk.length == FACT_BYTES {
            stream::write_all(out, &as_u32(end - start)?.to_le_bytes())?;
        } else {
            stream::copy_range(src, out, chunk.at, chunk.at + chunk.length)?;
        }
        stream::zeros(out, chunk.padded() - chunk.length)?;
    }
    stream::copy_range(src, out, layout.form_end, total)
}

fn as_u32(value: u64) -> Result<u32, AvError> {
    u32::try_from(value).map_err(|_| AvError::Malformed)
}
