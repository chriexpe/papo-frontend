//! Typed audio and video failures; never carries file contents, names or paths.

/// A recognised audio or video format the SDK cannot clean.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum UnsupportedMedia {
    /// A container the SDK recognises but has no cleaner for (AIFF, CAF, ASF/WMA, AMR, raw AAC,
    /// Monkey's Audio, `WavPack`, AVI, FLV, MPEG program streams).
    Container,
    /// A codec inside a supported container that the SDK does not clean (Ogg Theora or Speex).
    Codec,
    /// Several streams, or chained streams, in one Ogg file.
    Multiplexed,
    /// RF64 or BW64, the 64-bit WAV variants.
    Rf64,
    /// A fragmented MP4 (`moof`, `sidx`, `mvex`): its samples are spread over movie fragments
    /// the cleaner does not walk.
    Fragmented,
    /// A file the SDK cannot cut without re-encoding: MP3, Vorbis, Ogg FLAC, compressed WAV,
    /// codec frames of varying length; or a video, or M4A, without a platform exporter to cut it.
    Trim,
}

/// Why an audio or video file could not be recognised, cleaned or verified.
///
/// Anonymizing fails closed: a file the SDK recognises as audio or video but cannot prove clean
/// is refused, never sent as it is.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum AvError {
    /// A recognised audio or video format the SDK cannot clean.
    #[error("media format cannot be cleaned")]
    Unsupported(UnsupportedMedia),
    /// The file is damaged or uses a structure the walker does not understand.
    #[error("media structure not understood")]
    Malformed,
    /// The file has a valid structure but no media in it.
    #[error("no media in the file")]
    Empty,
    /// A prepared file still holds something outside the keep-list.
    #[error("prepared media is not clean")]
    NotClean,
    /// Reading the source or writing the result failed.
    #[error("media io failed ({0:?})")]
    Source(std::io::ErrorKind),
}
