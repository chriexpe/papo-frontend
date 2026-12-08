//! Audio and video containers: recognising them, cleaning them to a keep-list, and verifying a
//! prepared file. The SDK's Stage 2 of anonymizing, beside the image path (`images`).
//!
//! Owns the container walkers, their keep-lists and the verifier. Leaves staging, drafts and
//! dispatch to `outgoing`, and images to `images`.
//!
//! One contract: *the sent file plays the media and carries nothing else*. A cleaner copies the
//! media's own bytes unchanged (no decoding, no re-encoding) and rewrites only container
//! structure. The verifier walks a finished file and accounts for every byte as kept structure,
//! media data or zero padding; at [`Check::Privacy`] it also proves that the keep-list would
//! remove nothing more (the file is a fixed point of its cleaner). Anything a walker does not
//! understand is [`AvError::Malformed`] or a typed [`AvError::Unsupported`], never copied
//! through.
//!
//! Trimming (`trim`) cuts a file to a time range between its codec frames, also without
//! re-encoding, keeping the file's own metadata; anonymizing a trimmed file is a second pass.
//!
//! Supported here: Ogg (Opus, Vorbis, FLAC), WAV, FLAC and MP3 rewritten to their keep-lists, and
//! MP4/MOV/M4A (`iso_bmff`) and Matroska/WebM (`ebml`) neutralized in place. Trimming covers Ogg
//! Opus, WAV and FLAC; an M4A's grid is read here and its cut left to the exporter.

mod codec_config;
mod crc;
mod ebml;
mod error;
mod flac;
mod iso_bmff;
mod mp3;
mod ogg;
mod patch;
mod sniff;
mod stream;
mod tags;
mod trim;
mod wav;

pub use error::{AvError, UnsupportedMedia};
pub use trim::{TrimGrid, TrimRange};

use std::io::{BufRead, Read, Seek, Write};

/// An audio or video container the SDK cleans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MediaContainer {
    /// Ogg carrying Opus, Vorbis or FLAC.
    Ogg,
    /// RIFF/WAVE.
    Wav,
    /// Native FLAC.
    Flac,
    /// MPEG audio (MP3, and layers I and II).
    Mp3,
    /// ISO base media and `QuickTime`: MP4, MOV, M4A, 3GP.
    Mp4,
    /// Matroska and `WebM`.
    Matroska,
}

/// What the SDK can tell a client about an audio or video file before it is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct MediaInfo {
    /// The container.
    pub container: MediaContainer,
    /// Where the file can be cut, and its length; `None` when the SDK cannot trim it.
    pub trimming: Option<TrimGrid>,
}

/// How much a prepared file must prove.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Check {
    /// It is a well-formed file of its container, every byte accounted for, with media in it.
    Structure,
    /// [`Self::Structure`], and nothing in it is outside the keep-list.
    Privacy,
}

/// What a walk learned about a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Walked {
    /// Nothing outside the keep-list: cleaning would write the file unchanged.
    pub(crate) clean: bool,
}

/// Whether this file is an audio or video file the SDK cleans, from its first bytes (and, for a
/// file behind an `ID3v2` tag, the bytes after it): `Ok(Some(_))` for one it cleans, `Ok(None)`
/// for a file it does not recognise as audio or video, and the typed refusal of one it
/// recognises but cannot clean.
pub(crate) fn recognise<R: Read + Seek>(src: &mut R) -> Result<Option<MediaContainer>, AvError> {
    stream::rewind(src)?;
    let found = sniff::sniff(src);
    stream::rewind(src)?;
    found
}

/// Streams `src` through its container's keep-list into `out`.
pub(crate) fn clean<R: BufRead + Seek>(
    container: MediaContainer,
    src: &mut R,
    out: &mut dyn Write,
) -> Result<(), AvError> {
    stream::rewind(src)?;
    match container {
        MediaContainer::Ogg => ogg::clean(src, out),
        MediaContainer::Wav => wav::clean(src, out),
        MediaContainer::Flac => flac::clean(src, out),
        MediaContainer::Mp3 => mp3::clean(src, out),
        MediaContainer::Mp4 => iso_bmff::clean(src, out),
        MediaContainer::Matroska => ebml::clean(src, out),
    }
}

/// Applies an export container's canonical keep-list to a private scratch file before hashing
/// or publication. The caller proves the file has no other links and verifies the result.
pub(crate) fn clean_private_export(
    container: MediaContainer,
    file: &mut std::fs::File,
) -> Result<(), AvError> {
    let mut reader = std::io::BufReader::new(&mut *file);
    let patch = match container {
        MediaContainer::Mp4 => iso_bmff::patch(&mut reader)?,
        MediaContainer::Matroska => ebml::patch(&mut reader)?,
        _ => return Err(AvError::Unsupported(UnsupportedMedia::Container)),
    };
    patch.apply_to_private_file(file)
}

/// Walks a prepared file of `container` and proves what `check` asks.
pub(crate) fn verify<R: BufRead + Seek>(
    container: MediaContainer,
    src: &mut R,
    check: Check,
) -> Result<(), AvError> {
    let walked = walk(container, src)?;
    if check == Check::Privacy && !walked.clean {
        return Err(AvError::NotClean);
    }
    Ok(())
}

/// Recognises and walks a staged file: the inspection a client shows before Send. A file that
/// fails here cannot be anonymized.
pub(crate) fn inspect<R: BufRead + Seek>(src: &mut R) -> Result<Option<MediaInfo>, AvError> {
    let Some(container) = recognise(src)? else {
        return Ok(None);
    };
    verify(container, src, Check::Structure)?;
    let trimming = trim::grid(container, src)?;
    stream::rewind(src)?;
    Ok(Some(MediaInfo {
        container,
        trimming,
    }))
}

/// The trim grid of an audio-only MP4 (an M4A of one AAC track), read from its movie box alone
/// without walking the file; `None` for anything else, a video or a file it can't read included.
pub(crate) fn audio_only_grid<R: Read + Seek>(src: &mut R) -> Option<TrimGrid> {
    let grid = iso_bmff::grid(src).ok().flatten();
    let _ = stream::rewind(src);
    grid
}

/// Streams `src` into `out` keeping only `range`, cut between the file's codec frames
/// ([`TrimGrid::snap`]); the file's own metadata stays.
pub(crate) fn trim<R: BufRead + Seek>(
    container: MediaContainer,
    src: &mut R,
    out: &mut dyn Write,
    range: TrimRange,
) -> Result<(), AvError> {
    trim::trim(container, src, out, range)
}

/// The inspection [`crate::OutgoingService::inspect_attachment`] gives an audio file, run on
/// bytes in memory: for other crates' tests of the files they make (a recorder's output).
/// # Errors
/// The typed refusal of a recognised file that can't be walked.
#[cfg(feature = "test-support")]
pub fn inspect_media_bytes(bytes: &[u8]) -> Result<Option<MediaInfo>, AvError> {
    inspect(&mut std::io::Cursor::new(bytes))
}

fn walk<R: BufRead + Seek>(container: MediaContainer, src: &mut R) -> Result<Walked, AvError> {
    stream::rewind(src)?;
    match container {
        MediaContainer::Ogg => ogg::walk(src),
        MediaContainer::Wav => wav::walk(src),
        MediaContainer::Flac => flac::walk(src),
        MediaContainer::Mp3 => mp3::walk(src),
        MediaContainer::Mp4 => iso_bmff::walk(src),
        MediaContainer::Matroska => ebml::walk(src),
    }
}

#[cfg(test)]
mod tests;
