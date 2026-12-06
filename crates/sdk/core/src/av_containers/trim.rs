//! Cutting an audio file to a time range without re-encoding: where a cut can land, and the
//! dispatch to each container's trimmer.
//!
//! Owns the time grid (a file's codec frames, read from the file) and snapping a requested range
//! onto it: the start moves back to the frame it falls in, the end forward to the end of its
//! frame, so the cut keeps whole frames and the times a client shows are the times sent. Leaves
//! the rewriting itself to the containers (`ogg::trim`, `wav::trim`, `flac::trim`), and
//! anonymizing to the cleaners: a trim keeps the file's own metadata, and anonymizing a trimmed
//! file is a separate pass over it.
//!
//! Trimmed here: Ogg Opus (cut between packets, all of one duration), WAV with PCM or float
//! samples (cut between samples), and native FLAC with a fixed block size (cut between frames).
//! An M4A (one AAC track) has a grid too, but its cut is a copy by the platform's exporter
//! (`outgoing::export`); here it is refused like any file without a trimmer. Others have no grid
//! ([`MediaInfo::trimming`](super::MediaInfo) is `None`) and a trim of them is refused with
//! [`UnsupportedMedia::Trim`].

use super::{AvError, MediaContainer, UnsupportedMedia, flac, iso_bmff, ogg, stream, wav};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Seek, Write};

const MICROS_PER_SECOND: u128 = 1_000_000;

/// The part of an audio file to keep, in microseconds from its start: `start_us` included,
/// `end_us` excluded. Stored as asked; the cut lands on the file's frames ([`TrimGrid::snap`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrimRange {
    /// Where the kept part starts.
    pub start_us: u64,
    /// Where the kept part ends; after `start_us`.
    pub end_us: u64,
}

/// Where a file can be cut: its sample rate, its length in samples, and its codec frames.
///
/// Frame boundaries fall every `frame_samples` samples, shifted back by `offset_samples` (an Opus
/// stream's pre-skip: its first frame is partly hidden), plus the file's start and end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrimGrid {
    sample_rate_hz: u32,
    total_samples: u64,
    frame_samples: u32,
    offset_samples: u32,
    /// Where a player puts the first sample (an Opus stream's origin); grid times are counted
    /// from that sample.
    start_samples: u64,
}

impl TrimGrid {
    /// A grid of `total_samples` at `sample_rate_hz`, its frames `frame_samples` long and
    /// shifted back by `offset_samples`; `None` when the numbers cannot describe a file (no
    /// rate, no samples, no frame). The SDK makes these from a file ([`super::MediaInfo`]); a
    /// client makes one only to test against.
    #[must_use]
    pub fn new(
        sample_rate_hz: u32,
        total_samples: u64,
        frame_samples: u32,
        offset_samples: u32,
    ) -> Option<Self> {
        (sample_rate_hz > 0 && total_samples > 0 && frame_samples > 0).then_some(Self {
            sample_rate_hz,
            total_samples,
            frame_samples,
            offset_samples,
            start_samples: 0,
        })
    }

    /// The grid of a file whose first sample a player shows `start_samples` in (an Ogg Opus
    /// stream with a positive origin, RFC 7845 §4.5).
    #[must_use]
    pub const fn starting_at(mut self, start_samples: u64) -> Self {
        self.start_samples = start_samples;
        self
    }

    /// How far into its own timeline a player shows the file's first sample, in microseconds:
    /// a player's position less this is a time on this grid. Zero for most files; a live
    /// recording's Opus stream may start later.
    #[must_use]
    pub fn start_us(&self) -> u64 {
        self.micros(self.start_samples)
    }

    /// The file's length in microseconds.
    #[must_use]
    pub fn duration_us(&self) -> u64 {
        self.micros(self.total_samples)
    }

    /// One codec frame in microseconds (rounded down): the step a cut moves by. A WAV file's
    /// frame is one sample.
    #[must_use]
    pub fn frame_us(&self) -> u64 {
        self.micros(u64::from(self.frame_samples))
    }

    /// `range` as it will be cut: the start moved back to its frame's start, the end forward to
    /// its frame's end, both within the file. `None` when nothing would be kept. The cut file
    /// plays the samples between the two; its own length in microseconds, rounded down from
    /// them, may be 1 µs under `end_us - start_us`.
    #[must_use]
    pub fn snap(&self, range: TrimRange) -> Option<TrimRange> {
        let (start, end) = self.samples(range)?;
        Some(TrimRange {
            start_us: self.micros(start),
            end_us: self.micros(end),
        })
    }

    /// The snapped range in samples, the end excluded.
    pub(super) fn samples(&self, range: TrimRange) -> Option<(u64, u64)> {
        if range.start_us >= range.end_us {
            return None;
        }
        let start = self.sample_before(range.start_us);
        if start >= self.total_samples {
            return None;
        }
        let start = self.floor(start);
        let end = self.ceil(self.sample_at(range.end_us).min(self.total_samples));
        (start < end).then_some((start, end))
    }

    #[cfg(test)]
    pub(super) const fn total_samples(&self) -> u64 {
        self.total_samples
    }

    /// Microseconds to the sample they fall in: the inverse of `micros`, so a snapped time read
    /// back lands on the same sample.
    fn sample_before(&self, micros: u64) -> u64 {
        let scaled = u128::from(micros) * u128::from(self.sample_rate_hz) / MICROS_PER_SECOND;
        let sample = u64::try_from(scaled).unwrap_or(u64::MAX);
        // `micros` rounds down, so a sample's own time can read back as the sample before it.
        if self.micros(sample.saturating_add(1)) <= micros {
            sample.saturating_add(1)
        } else {
            sample
        }
    }

    /// Microseconds to the first sample at or after them: the inverse of `micros`, so a snapped
    /// time read back lands on the same sample.
    fn sample_at(&self, micros: u64) -> u64 {
        let scaled = u128::from(micros) * u128::from(self.sample_rate_hz);
        u64::try_from(scaled.div_ceil(MICROS_PER_SECOND)).unwrap_or(u64::MAX)
    }

    fn micros(&self, samples: u64) -> u64 {
        let scaled = u128::from(samples) * MICROS_PER_SECOND / u128::from(self.sample_rate_hz);
        u64::try_from(scaled).unwrap_or(u64::MAX)
    }

    /// The last boundary at or before `sample`.
    fn floor(&self, sample: u64) -> u64 {
        let (frame, offset) = (
            u64::from(self.frame_samples),
            u64::from(self.offset_samples),
        );
        ((sample + offset) / frame * frame).saturating_sub(offset)
    }

    /// The first boundary at or after `sample`, the file's end at the most.
    fn ceil(&self, sample: u64) -> u64 {
        let (frame, offset) = (
            u64::from(self.frame_samples),
            u64::from(self.offset_samples),
        );
        ((sample + offset).div_ceil(frame) * frame)
            .saturating_sub(offset)
            .min(self.total_samples)
    }
}

/// The grid of a file already walked as well-formed; `None` when it cannot be trimmed.
pub(super) fn grid<R: BufRead + Seek>(
    container: MediaContainer,
    src: &mut R,
) -> Result<Option<TrimGrid>, AvError> {
    stream::rewind(src)?;
    let grid = match container {
        MediaContainer::Ogg => ogg::trim::grid(src),
        MediaContainer::Wav => wav::trim::grid(src),
        MediaContainer::Flac => flac::trim::grid(src),
        // An M4A's frames, for its cut through the platform's exporter; video is planned from
        // its probe (`video_plan`).
        MediaContainer::Mp4 => iso_bmff::grid(src),
        MediaContainer::Mp3 | MediaContainer::Matroska => Ok(None),
    };
    // A structure the trimmer does not take is a file it does not cut, not a damaged one: the
    // walker has already accepted it.
    match grid {
        Err(reason @ (AvError::Malformed | AvError::Unsupported(_) | AvError::Empty)) => {
            log::debug!("a {container:?} file the trimmer does not cut: {reason:?}");
            Ok(None)
        }
        other => other,
    }
}

/// Streams `src` into `out` keeping only `range` (snapped to the file's frames), with the file's
/// own metadata.
/// # Errors
/// [`UnsupportedMedia::Trim`] for a file without a grid, [`AvError::Empty`] when the snapped
/// range keeps nothing, and the walkers' refusals.
pub(super) fn trim<R: BufRead + Seek>(
    container: MediaContainer,
    src: &mut R,
    out: &mut dyn Write,
    range: TrimRange,
) -> Result<(), AvError> {
    let grid = grid(container, src)?.ok_or(AvError::Unsupported(UnsupportedMedia::Trim))?;
    let kept = grid.samples(range).ok_or(AvError::Empty)?;
    stream::rewind(src)?;
    match container {
        MediaContainer::Ogg => ogg::trim::trim(src, out, kept),
        MediaContainer::Wav => wav::trim::trim(src, out, kept),
        MediaContainer::Flac => flac::trim::trim(src, out, kept),
        MediaContainer::Mp3 | MediaContainer::Mp4 | MediaContainer::Matroska => {
            Err(AvError::Unsupported(UnsupportedMedia::Trim))
        }
    }
}

#[cfg(test)]
mod tests;
