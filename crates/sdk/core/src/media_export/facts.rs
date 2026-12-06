//! What an exporter's probe reads from a source: its length, its video and audio streams, and
//! where a cut can start without re-encoding. Typed values only; a platform maps its tool's
//! names onto these and leaves out what it cannot read.

use std::sync::Arc;

/// The most keyframes a probe reports; a source with more is refused by the probe rather than
/// listed (a day of video with a keyframe a second).
pub const MAX_KEYFRAMES: usize = 100_000;

/// What a probe read from a source.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct MediaFacts {
    /// The source's length, in microseconds, from its first presented frame or sample.
    pub duration_us: u64,
    /// Its container.
    pub container: ProbedContainer,
    /// Its video stream: the first one that is not attached cover art.
    pub video: Option<VideoFacts>,
    /// Its audio streams, in order.
    pub audio: Vec<AudioFacts>,
    /// Subtitle, data and attachment streams (cover art not counted): a re-encode cannot carry
    /// them into MP4.
    pub other_streams: u16,
    /// Where the video can be cut without re-encoding, in microseconds on the same timeline as
    /// `duration_us`, ascending; empty without video. At most [`MAX_KEYFRAMES`].
    pub keyframes_us: Arc<[u64]>,
    /// The source's size, in bytes.
    pub size_bytes: u64,
}

impl MediaFacts {
    /// Facts for a source of `duration_us` and `size_bytes` with nothing read yet; the probe
    /// fills in what it reads.
    #[must_use]
    pub fn new(container: ProbedContainer, duration_us: u64, size_bytes: u64) -> Self {
        Self {
            duration_us,
            container,
            video: None,
            audio: Vec::new(),
            other_streams: 0,
            keyframes_us: Arc::from([]),
            size_bytes,
        }
    }

    /// The bits per second of the whole source, `None` for an empty one.
    #[must_use]
    pub fn bitrate_bps(&self) -> Option<u64> {
        let bits = u128::from(self.size_bytes).checked_mul(8_000_000)?;
        let bps = bits.checked_div(u128::from(self.duration_us))?;
        u64::try_from(bps).ok()
    }
}

/// The source's container, as far as exporting goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProbedContainer {
    /// ISO base media and `QuickTime`: MP4, MOV, M4A, 3GP.
    Mp4,
    /// Matroska and `WebM`.
    Matroska,
    /// Anything else the tool reads (AVI, MPEG-TS, FLV…): re-encoded only, never remuxed.
    Other,
}

/// A source's video stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct VideoFacts {
    /// Its codec.
    pub codec: VideoCoding,
    /// Its coded width, in pixels.
    pub width: u32,
    /// Its coded height, in pixels.
    pub height: u32,
    /// Its width as shown: sample aspect ratio and rotation applied.
    pub display_width: u32,
    /// Its height as shown: sample aspect ratio and rotation applied.
    pub display_height: u32,
    /// The clockwise turn a player applies: 0, 90, 180 or 270.
    pub rotation_degrees: u16,
    /// Its average frame rate, when the stream states one.
    pub frame_rate: Option<FrameRate>,
    /// Its frames are not evenly spaced (a screen or game recording, a phone's variable rate).
    pub variable_frame_rate: bool,
    /// Bits per sample of its pixels: 8 for ordinary video, 10 or 12 for HDR and pro formats.
    pub bit_depth: u8,
    /// Its chroma subsampling.
    pub chroma: Chroma,
    /// Its transfer is HDR (PQ or HLG): a re-encode must keep it or refuse.
    pub hdr: bool,
    /// Its bits per second, when the container states it.
    pub bitrate_bps: Option<u64>,
}

impl VideoFacts {
    /// The shorter side as shown, in pixels: what a resolution like "720p" names, for portrait
    /// video too.
    #[must_use]
    pub fn short_side(&self) -> u32 {
        self.display_width.min(self.display_height)
    }

    /// The longer side as shown, in pixels.
    #[must_use]
    pub fn long_side(&self) -> u32 {
        self.display_width.max(self.display_height)
    }
}

/// A frame rate as a fraction, frames per `denominator` seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameRate {
    /// Frames.
    pub numerator: u32,
    /// Seconds.
    pub denominator: u32,
}

impl FrameRate {
    /// A rate from its fraction; `None` for zero frames or seconds.
    #[must_use]
    pub const fn new(numerator: u32, denominator: u32) -> Option<Self> {
        if numerator == 0 || denominator == 0 {
            None
        } else {
            Some(Self {
                numerator,
                denominator,
            })
        }
    }

    /// Frames per thousand seconds, rounded down: 29 970 for NTSC video.
    #[must_use]
    pub fn millihertz(self) -> u64 {
        u64::from(self.numerator) * 1000 / u64::from(self.denominator)
    }
}

/// A video codec, as far as exporting goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum VideoCoding {
    /// H.264 / AVC.
    H264,
    /// H.265 / HEVC.
    Hevc,
    /// VP8.
    Vp8,
    /// VP9.
    Vp9,
    /// AV1.
    Av1,
    /// Anything else (MPEG-4 Part 2, `MJPEG`, `ProRes`…).
    Other,
}

/// An audio codec, as far as exporting goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AudioCoding {
    /// AAC.
    Aac,
    /// Opus.
    Opus,
    /// MP3.
    Mp3,
    /// Vorbis.
    Vorbis,
    /// FLAC.
    Flac,
    /// Uncompressed PCM.
    Pcm,
    /// Anything else (AC-3, AMR…).
    Other,
}

/// A source's audio stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct AudioFacts {
    /// Its codec.
    pub codec: AudioCoding,
    /// Its channels.
    pub channels: u16,
    /// Its sample rate, in hertz.
    pub sample_rate_hz: u32,
    /// Its bits per second, when the container states it.
    pub bitrate_bps: Option<u64>,
}

impl AudioFacts {
    /// An audio stream with no bitrate known.
    #[must_use]
    pub const fn new(codec: AudioCoding, channels: u16, sample_rate_hz: u32) -> Self {
        Self {
            codec,
            channels,
            sample_rate_hz,
            bitrate_bps: None,
        }
    }
}

impl VideoFacts {
    /// A video stream shown at its coded size, unrotated, 8-bit 4:2:0 SDR, with nothing else
    /// known; the probe fills in what it reads.
    #[must_use]
    pub const fn new(codec: VideoCoding, width: u32, height: u32) -> Self {
        Self {
            codec,
            width,
            height,
            display_width: width,
            display_height: height,
            rotation_degrees: 0,
            frame_rate: None,
            variable_frame_rate: false,
            bit_depth: 8,
            chroma: Chroma::Yuv420,
            hdr: false,
            bitrate_bps: None,
        }
    }
}

/// Chroma subsampling of a video's pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Chroma {
    /// 4:2:0, what every player decodes.
    Yuv420,
    /// 4:2:2.
    Yuv422,
    /// 4:4:4, or RGB.
    Yuv444,
    /// Anything else (monochrome, paletted).
    Other,
}
