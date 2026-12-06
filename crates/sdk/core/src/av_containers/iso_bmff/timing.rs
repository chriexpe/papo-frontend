//! Where an M4A can be cut: an audio-only file of one AAC track, every frame 1024 samples, its
//! encoder priming (the edit list's media time) hidden before the first sample a player shows.
//! The cut itself is the platform exporter's (a copy of the frames kept); this module only says
//! where frames start, so the times shown are the times sent and no edit list has to hide part
//! of a frame.

use super::boxes::{self, BoxHeader};
use super::{MAX_MOVIE_BYTES, TopLevel, top_level_header};
use crate::av_containers::{AvError, TrimGrid, stream};
use std::io::{Read, Seek};

/// Samples in one AAC-LC frame.
const AAC_FRAME_SAMPLES: u32 = 1024;
/// The least sample clock taken for audio.
const MIN_TIMESCALE: u64 = 8000;

/// The grid of an audio-only, single-track AAC file; `None` for anything else (video, several
/// tracks, frames of other lengths, an edit list with gaps).
pub(in crate::av_containers) fn grid<R: Read + Seek>(
    src: &mut R,
) -> Result<Option<TrimGrid>, AvError> {
    let Some(movie) = read_movie(src)? else {
        return Ok(None);
    };
    let moov = boxes::header(&movie, 0, movie.len())?;
    let tracks: Vec<BoxHeader> = boxes::children(&movie, moov.payload, moov.end)?
        .into_iter()
        .filter(|child| &child.kind == b"trak")
        .collect();
    let [track] = tracks.as_slice() else {
        return Ok(None);
    };
    track_grid(&movie, track)
}

fn read_movie<R: Read + Seek>(src: &mut R) -> Result<Option<Vec<u8>>, AvError> {
    let total = stream::length(src)?;
    let mut at = 0;
    while let Some(TopLevel {
        kind,
        fields_end: _,
        payload: _,
        end,
    }) = top_level_header(src, at, total)?
    {
        if &kind == b"moov" {
            let length = end - at;
            if length > MAX_MOVIE_BYTES {
                return Err(AvError::Malformed);
            }
            stream::seek(src, at)?;
            let mut movie = vec![0; usize::try_from(length).map_err(|_| AvError::Malformed)?];
            src.read_exact(&mut movie)
                .map_err(|error| AvError::Source(error.kind()))?;
            return Ok(Some(movie));
        }
        at = end;
    }
    Ok(None)
}

fn child(movie: &[u8], parent: &BoxHeader, kind: [u8; 4]) -> Result<Option<BoxHeader>, AvError> {
    Ok(boxes::children(movie, parent.payload, parent.end)?
        .into_iter()
        .find(|child| child.kind == kind))
}

fn track_grid(movie: &[u8], trak: &BoxHeader) -> Result<Option<TrimGrid>, AvError> {
    let Some(mdia) = child(movie, trak, *b"mdia")? else {
        return Ok(None);
    };
    let (Some(hdlr), Some(mdhd), Some(minf)) = (
        child(movie, &mdia, *b"hdlr")?,
        child(movie, &mdia, *b"mdhd")?,
        child(movie, &mdia, *b"minf")?,
    ) else {
        return Ok(None);
    };
    // hdlr: version and flags, pre_defined, then the handler type.
    if movie.get(hdlr.payload + 8..hdlr.payload + 12) != Some(b"soun") {
        return Ok(None);
    }
    let timescale = match boxes::be::<1>(movie, mdhd.payload)? {
        0 => boxes::be::<4>(movie, mdhd.payload + 12)?,
        1 => boxes::be::<4>(movie, mdhd.payload + 20)?,
        _ => return Ok(None),
    };
    if timescale < MIN_TIMESCALE {
        return Ok(None);
    }
    let Some(stbl) = child(movie, &minf, *b"stbl")? else {
        return Ok(None);
    };
    let (Some(stsd), Some(stts)) = (
        child(movie, &stbl, *b"stsd")?,
        child(movie, &stbl, *b"stts")?,
    ) else {
        return Ok(None);
    };
    // stsd: version and flags, the entry count, then the first entry.
    let entries = boxes::children(movie, stsd.payload + 8, stsd.end)?;
    if entries.len() != 1 || &entries[0].kind != b"mp4a" {
        return Ok(None);
    }
    let Some(samples) = sample_count(movie, &stts)? else {
        return Ok(None);
    };
    let (priming, shown) = match child(movie, trak, *b"edts")? {
        Some(edts) => match edit(movie, &edts)? {
            Some(Edit::Whole) => (0, samples),
            Some(Edit::Part {
                media_time,
                segment,
            }) => {
                // The segment is in the movie's timescale; the samples in the track's.
                let Some(movie_scale) = movie_timescale(movie)? else {
                    return Ok(None);
                };
                let segment = u128::from(segment) * u128::from(timescale) / u128::from(movie_scale);
                let after = samples.saturating_sub(media_time);
                let shown = u64::try_from(segment).map_or(after, |segment| segment.min(after));
                (media_time, shown)
            }
            None => return Ok(None),
        },
        None => (0, samples),
    };
    let (Ok(rate), Ok(offset)) = (u32::try_from(timescale), u32::try_from(priming)) else {
        return Ok(None);
    };
    Ok(TrimGrid::new(
        rate,
        shown,
        AAC_FRAME_SAMPLES,
        offset % AAC_FRAME_SAMPLES,
    ))
}

/// The track's samples in its timescale, when every frame but the last is 1024 samples long.
fn sample_count(movie: &[u8], stts: &BoxHeader) -> Result<Option<u64>, AvError> {
    let count = boxes::be::<4>(movie, stts.payload + 4)?;
    let mut total: u64 = 0;
    let mut at = stts.payload + 8;
    for index in 0..count {
        let frames = boxes::be::<4>(movie, at)?;
        let delta = boxes::be::<4>(movie, at + 4)?;
        let last = index + 1 == count;
        let uniform = delta == u64::from(AAC_FRAME_SAMPLES) || (last && frames == 1);
        if !uniform {
            return Ok(None);
        }
        total = total
            .checked_add(frames.checked_mul(delta).ok_or(AvError::Malformed)?)
            .ok_or(AvError::Malformed)?;
        at += 8;
    }
    Ok(Some(total))
}

/// What a track's edit list shows of it.
enum Edit {
    /// No edit list: every sample.
    Whole,
    /// One edit: from `media_time` (the encoder's priming, in the track's timescale), for
    /// `segment` (in the movie's timescale; the padding after it is hidden).
    Part { media_time: u64, segment: u64 },
}

/// The track's one edit of normal rate; `None` for empty edits, several edits or another rate.
fn edit(movie: &[u8], edts: &BoxHeader) -> Result<Option<Edit>, AvError> {
    let Some(elst) = child(movie, edts, *b"elst")? else {
        return Ok(Some(Edit::Whole));
    };
    let version = boxes::be::<1>(movie, elst.payload)?;
    let count = boxes::be::<4>(movie, elst.payload + 4)?;
    if count != 1 {
        return Ok(None);
    }
    let entry = elst.payload + 8;
    let (segment, media_time, rate_at) = match version {
        0 => (
            boxes::be::<4>(movie, entry)?,
            boxes::be::<4>(movie, entry + 4)?,
            entry + 8,
        ),
        1 => (
            boxes::be::<8>(movie, entry)?,
            boxes::be::<8>(movie, entry + 8)?,
            entry + 16,
        ),
        _ => return Ok(None),
    };
    // −1 (an empty edit) reads as the largest value: not a priming.
    let negative = if version == 0 {
        media_time > u64::from(u32::MAX >> 1)
    } else {
        media_time > u64::MAX >> 1
    };
    if negative || boxes::be::<4>(movie, rate_at)? != 0x0001_0000 {
        return Ok(None);
    }
    Ok(Some(Edit::Part {
        media_time,
        segment,
    }))
}

/// The movie header's timescale, in which edit lists count.
fn movie_timescale(movie: &[u8]) -> Result<Option<u64>, AvError> {
    let moov = boxes::header(movie, 0, movie.len())?;
    let Some(mvhd) = child(movie, &moov, *b"mvhd")? else {
        return Ok(None);
    };
    let scale = match boxes::be::<1>(movie, mvhd.payload)? {
        0 => boxes::be::<4>(movie, mvhd.payload + 12)?,
        1 => boxes::be::<4>(movie, mvhd.payload + 20)?,
        _ => return Ok(None),
    };
    Ok((scale > 0).then_some(scale))
}

#[cfg(test)]
mod tests {
    //! Grids of M4A files made by `FFmpeg`'s AAC encoder and muxer, and the files that have none.

    use super::*;
    use std::io::Cursor;

    fn fixture(name: &str) -> Vec<u8> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/av_containers/testdata")
            .join(name);
        std::fs::read(path).unwrap()
    }

    #[test]
    fn an_aac_m4a_cuts_on_its_frames_after_the_priming() {
        // One second at 16 kHz in 17 frames of 1024, the first hidden as priming, the padding
        // after 16 000 samples hidden by the edit's segment.
        let grid = grid(&mut Cursor::new(fixture("aac-only.m4a")))
            .unwrap()
            .unwrap();
        assert_eq!(grid.duration_us(), 1_000_000);
        assert_eq!(grid.frame_us(), 64_000);
        let kept = grid
            .snap(crate::TrimRange {
                start_us: 100_000,
                end_us: 300_000,
            })
            .unwrap();
        assert_eq!((kept.start_us, kept.end_us), (64_000, 320_000));
    }

    #[test]
    fn an_m4a_with_cover_art_in_its_metadata_still_cuts() {
        let grid = grid(&mut Cursor::new(fixture("tagged.m4a")))
            .unwrap()
            .unwrap();
        assert_eq!(grid.duration_us(), 400_000);
    }

    #[test]
    fn video_and_several_tracks_have_no_grid() {
        assert_eq!(grid(&mut Cursor::new(fixture("tagged.mp4"))).unwrap(), None);
        assert_eq!(grid(&mut Cursor::new(fixture("tagged.mov"))).unwrap(), None);
    }
}
