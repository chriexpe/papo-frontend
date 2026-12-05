//! WAV keep-list: `fmt `, `fact` and `data`, in that order, and nothing else.
//!
//! `LIST`/`INFO`, `bext` (broadcast metadata), `iXML`, `id3 `, cue points and every unknown
//! chunk go, as does anything after the RIFF form. A pad byte is written as zero, so it can
//! carry nothing. RF64/BW64 is refused at recognition; a form or `data` chunk that claims more
//! bytes than the file holds is malformed (an unfinished recording is not guessed at).

pub(super) mod trim;

use super::{AvError, Walked, stream};
use crate::riff::{self, Chunk, RiffError};
use std::io::{BufRead, Seek, Write};

const MAX_CHUNKS: usize = 4096;
/// A `fmt ` payload's fixed part: format tag, channels, sample rate, byte rate, block align and
/// bits per sample.
const FORMAT_MIN_BYTES: u64 = 16;
/// A `fact` payload: the sample count.
const FACT_BYTES: u64 = 4;
/// The most extra format bytes (`cbSize`) a format other than PCM, float or extensible may
/// carry (ADPCM's coefficient table is 32).
const MAX_EXTRA_FORMAT_BYTES: u64 = 64;
const PCM: u16 = 1;
const FLOAT: u16 = 3;
const EXTENSIBLE: u16 = 0xFFFE;
/// `WAVE_FORMAT_EXTENSIBLE`'s extra bytes: valid bits, channel mask, sub-format.
const EXTENSIBLE_EXTRA_BYTES: u64 = 22;

/// The chunks the keep-list writes, found by a walk.
struct Layout {
    format: Chunk,
    fact: Option<Chunk>,
    data: Chunk,
    /// Every chunk of the form, in order.
    chunks: Vec<Chunk>,
    /// Where the RIFF form ends.
    form_end: u64,
    clean: bool,
}

fn riff_error(error: RiffError) -> AvError {
    match error {
        RiffError::Malformed => AvError::Malformed,
        RiffError::Source(kind) => AvError::Source(kind),
    }
}

fn layout<R: BufRead + Seek>(src: &mut R) -> Result<Layout, AvError> {
    let total = stream::length(src)?;
    stream::rewind(src)?;
    let mut head = [0_u8; 12];
    stream::read_exact(src, &mut head)?;
    if &head[..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return Err(AvError::Malformed);
    }
    let end = 8 + u64::from(u32::from_le_bytes([head[4], head[5], head[6], head[7]]));
    if end > total || end < 12 {
        return Err(AvError::Malformed);
    }
    let chunks = riff::list(src, 12, end, MAX_CHUNKS).map_err(riff_error)?;
    let mut format = None;
    let mut fact = None;
    let mut data = None;
    let mut kept_in_order = true;
    for chunk in &chunks {
        let slot = match &chunk.kind {
            b"fmt " => &mut format,
            b"fact" => &mut fact,
            b"data" => &mut data,
            _ => continue,
        };
        if slot.replace(*chunk).is_some() {
            return Err(AvError::Malformed);
        }
    }
    let (Some(format), Some(data)) = (format, data) else {
        return Err(AvError::Malformed);
    };
    if format.at > data.at
        || format.length < FORMAT_MIN_BYTES
        || fact.is_some_and(|fact| fact.length != FACT_BYTES)
    {
        return Err(AvError::Malformed);
    }
    check_format(src, format)?;
    if data.length == 0 {
        return Err(AvError::Empty);
    }
    let kept: Vec<&Chunk> = chunks
        .iter()
        .filter(|chunk| matches!(&chunk.kind, b"fmt " | b"fact" | b"data"))
        .collect();
    let expected: Vec<&[u8; 4]> = [Some(b"fmt "), fact.map(|_| b"fact"), Some(b"data")]
        .into_iter()
        .flatten()
        .collect();
    kept_in_order &= kept.iter().map(|chunk| &chunk.kind).eq(expected);
    let pads_zero = pads_are_zero(src, &kept)?;
    let clean = kept_in_order && kept.len() == chunks.len() && end == total && pads_zero;
    Ok(Layout {
        format,
        fact,
        data,
        chunks,
        form_end: end,
        clean,
    })
}

/// A format the header describes sensibly (channels, sample rate and block alignment set) at
/// exactly its own length: 16 bytes, or 18 and the extra bytes it declares (none for PCM and
/// float, 22 for `WAVE_FORMAT_EXTENSIBLE`), so nothing can ride after it.
fn check_format<R: BufRead + Seek>(src: &mut R, format: Chunk) -> Result<(), AvError> {
    stream::seek(src, format.at)?;
    let mut fixed = [0_u8; 18];
    let read = usize::try_from(format.length.min(18)).unwrap_or(16);
    stream::read_exact(src, &mut fixed[..read])?;
    let tag = u16::from_le_bytes([fixed[0], fixed[1]]);
    if format.length != FORMAT_MIN_BYTES {
        let extra = u64::from(u16::from_le_bytes([fixed[16], fixed[17]]));
        let allowed = match tag {
            PCM | FLOAT => extra == 0,
            EXTENSIBLE => extra == EXTENSIBLE_EXTRA_BYTES,
            _ => extra <= MAX_EXTRA_FORMAT_BYTES,
        };
        if read < 18 || !allowed || format.length != 18 + extra {
            return Err(AvError::Malformed);
        }
    }
    let channels = u16::from_le_bytes([fixed[2], fixed[3]]);
    let sample_rate = u32::from_le_bytes([fixed[4], fixed[5], fixed[6], fixed[7]]);
    let block_align = u16::from_le_bytes([fixed[12], fixed[13]]);
    if channels == 0 || sample_rate == 0 || block_align == 0 {
        return Err(AvError::Malformed);
    }
    Ok(())
}

fn pads_are_zero<R: BufRead + Seek>(src: &mut R, chunks: &[&Chunk]) -> Result<bool, AvError> {
    for chunk in chunks {
        if chunk.length & 1 == 1 {
            stream::seek(src, chunk.at + chunk.length)?;
            let mut pad = [0_u8; 1];
            stream::read_exact(src, &mut pad)?;
            if pad[0] != 0 {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

pub(super) fn walk<R: BufRead + Seek>(src: &mut R) -> Result<Walked, AvError> {
    Ok(Walked {
        clean: layout(src)?.clean,
    })
}

pub(super) fn clean<R: BufRead + Seek>(src: &mut R, out: &mut dyn Write) -> Result<(), AvError> {
    let layout = layout(src)?;
    let kept: Vec<Chunk> = [Some(layout.format), layout.fact, Some(layout.data)]
        .into_iter()
        .flatten()
        .collect();
    let form_bytes = 4 + kept.iter().map(|chunk| 8 + chunk.padded()).sum::<u64>();
    let form_bytes = u32::try_from(form_bytes).map_err(|_| AvError::Malformed)?;
    stream::write_all(out, b"RIFF")?;
    stream::write_all(out, &form_bytes.to_le_bytes())?;
    stream::write_all(out, b"WAVE")?;
    for chunk in kept {
        let length = u32::try_from(chunk.length).map_err(|_| AvError::Malformed)?;
        stream::write_all(out, &chunk.kind)?;
        stream::write_all(out, &length.to_le_bytes())?;
        stream::copy_range(src, out, chunk.at, chunk.at + chunk.length)?;
        stream::zeros(out, chunk.padded() - chunk.length)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    //! Chunk-level checks on synthetic WAV files.

    use super::*;
    use std::io::Cursor;

    fn chunk(kind: [u8; 4], payload: &[u8], pad: u8) -> Vec<u8> {
        let mut bytes = kind.to_vec();
        bytes.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_le_bytes());
        bytes.extend_from_slice(payload);
        if payload.len() % 2 == 1 {
            bytes.push(pad);
        }
        bytes
    }

    fn format() -> Vec<u8> {
        // PCM, mono, 8 kHz, 16 kB/s, block 2, 16 bits.
        let mut payload = vec![1, 0, 1, 0];
        payload.extend_from_slice(&8000_u32.to_le_bytes());
        payload.extend_from_slice(&16000_u32.to_le_bytes());
        payload.extend_from_slice(&[2, 0, 16, 0]);
        chunk(*b"fmt ", &payload, 0)
    }

    fn wave(chunks: &[Vec<u8>], trailer: &[u8]) -> Vec<u8> {
        let body: Vec<u8> = chunks.concat();
        let mut file = b"RIFF".to_vec();
        file.extend_from_slice(&u32::try_from(body.len() + 4).unwrap().to_le_bytes());
        file.extend_from_slice(b"WAVE");
        file.extend_from_slice(&body);
        file.extend_from_slice(trailer);
        file
    }

    fn cleaned(file: &[u8]) -> Result<Vec<u8>, AvError> {
        let mut out = Vec::new();
        clean(&mut Cursor::new(file.to_vec()), &mut out)?;
        Ok(out)
    }

    fn walked(file: &[u8]) -> Result<Walked, AvError> {
        walk(&mut Cursor::new(file.to_vec()))
    }

    const SECRET: &[u8] = b"GPS-SECRET-48.8584N";

    #[test]
    fn metadata_chunks_and_trailers_go_and_the_samples_stay() {
        let samples = vec![7_u8; 400];
        let list = chunk(*b"LIST", &[b"INFOIART".as_slice(), SECRET].concat(), 0);
        let file = wave(
            &[
                chunk(*b"bext", SECRET, 0),
                format(),
                list,
                chunk(*b"data", &samples, 0),
                chunk(*b"iXML", SECRET, 0),
            ],
            SECRET,
        );
        assert!(!walked(&file).unwrap().clean);
        let out = cleaned(&file).unwrap();
        assert!(!out.windows(SECRET.len()).any(|window| window == SECRET));
        assert_eq!(out, wave(&[format(), chunk(*b"data", &samples, 0)], b""));
        assert!(walked(&out).unwrap().clean);
    }

    #[test]
    fn a_pad_byte_is_written_as_zero() {
        let file = wave(&[format(), chunk(*b"data", &[1, 2, 3], 0x5A)], b"");
        assert!(!walked(&file).unwrap().clean);
        let out = cleaned(&file).unwrap();
        assert_eq!(out.last(), Some(&0));
        assert!(walked(&out).unwrap().clean);
    }

    #[test]
    fn a_clean_file_is_its_own_cleaning() {
        let file = wave(&[format(), chunk(*b"data", &[1, 2, 3, 4], 0)], b"");
        assert!(walked(&file).unwrap().clean);
        assert_eq!(cleaned(&file).unwrap(), file);
    }

    #[test]
    fn format_and_fact_chunks_hold_nothing_past_their_fields() {
        let mut long_format = format();
        long_format[4] = 16 + 19;
        long_format.extend_from_slice(SECRET);
        long_format.push(0);
        let data = chunk(*b"data", &[1, 2], 0);
        assert_eq!(
            cleaned(&wave(&[long_format, data.clone()], b"")),
            Err(AvError::Malformed)
        );
        let fact = chunk(*b"fact", &[[4, 0, 0, 0].as_slice(), SECRET].concat(), 0);
        assert_eq!(
            cleaned(&wave(&[format(), fact, data.clone()], b"")),
            Err(AvError::Malformed)
        );
        let fact = chunk(*b"fact", &[1, 0, 0, 0], 0);
        assert!(cleaned(&wave(&[format(), fact, data], b"")).is_ok());
    }

    #[test]
    fn missing_repeated_or_overlong_chunks_are_refused() {
        let no_data = wave(&[format()], b"");
        assert_eq!(cleaned(&no_data), Err(AvError::Malformed));
        let twice = wave(&[format(), format(), chunk(*b"data", &[1, 2], 0)], b"");
        assert_eq!(cleaned(&twice), Err(AvError::Malformed));
        let data_first = wave(&[chunk(*b"data", &[1, 2], 0), format()], b"");
        assert_eq!(cleaned(&data_first), Err(AvError::Malformed));
        let mut truncated = wave(&[format(), chunk(*b"data", &[1; 64], 0)], b"");
        truncated.truncate(truncated.len() - 10);
        assert_eq!(cleaned(&truncated), Err(AvError::Malformed));
        let empty = wave(&[format(), chunk(*b"data", &[], 0)], b"");
        assert_eq!(cleaned(&empty), Err(AvError::Empty));
    }
}
