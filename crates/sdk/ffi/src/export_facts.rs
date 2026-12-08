//! Immutable typed probe facts; the native inspection remains the source for export planning.
use papo_sdk_ui::sdk;
/// The source container classification used by the export planner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiProbedContainer {
    /// ISO base-media or `QuickTime` container, including MP4, MOV and M4A.
    Mp4,
    /// Matroska or `WebM` container.
    Matroska,
    /// A readable container that can be re-encoded but cannot use the lossless copy path.
    Other,
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<sdk::ProbedContainer> for FfiProbedContainer {
    fn from(value: sdk::ProbedContainer) -> Self {
        match value {
            sdk::ProbedContainer::Mp4 => Self::Mp4,
            sdk::ProbedContainer::Matroska => Self::Matroska,
            sdk::ProbedContainer::Other => Self::Other,
            _ => Self::Unrecognized,
        }
    }
}
/// Video codec facts read by the native probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiVideoCoding {
    /// H.264 / AVC video.
    H264,
    /// H.265 / HEVC video.
    Hevc,
    /// VP8 video.
    Vp8,
    /// VP9 video.
    Vp9,
    /// AV1 video.
    Av1,
    /// Another codec understood by the native probe.
    Other,
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<sdk::VideoCoding> for FfiVideoCoding {
    fn from(value: sdk::VideoCoding) -> Self {
        match value {
            sdk::VideoCoding::H264 => Self::H264,
            sdk::VideoCoding::Hevc => Self::Hevc,
            sdk::VideoCoding::Vp8 => Self::Vp8,
            sdk::VideoCoding::Vp9 => Self::Vp9,
            sdk::VideoCoding::Av1 => Self::Av1,
            sdk::VideoCoding::Other => Self::Other,
            _ => Self::Unrecognized,
        }
    }
}
/// Audio codec facts read by the native probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAudioCoding {
    /// AAC audio.
    Aac,
    /// Opus audio.
    Opus,
    /// MP3 audio.
    Mp3,
    /// Vorbis audio.
    Vorbis,
    /// FLAC audio.
    Flac,
    /// Uncompressed PCM audio.
    Pcm,
    /// Another codec understood by the native probe.
    Other,
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<sdk::AudioCoding> for FfiAudioCoding {
    fn from(value: sdk::AudioCoding) -> Self {
        match value {
            sdk::AudioCoding::Aac => Self::Aac,
            sdk::AudioCoding::Opus => Self::Opus,
            sdk::AudioCoding::Mp3 => Self::Mp3,
            sdk::AudioCoding::Vorbis => Self::Vorbis,
            sdk::AudioCoding::Flac => Self::Flac,
            sdk::AudioCoding::Pcm => Self::Pcm,
            sdk::AudioCoding::Other => Self::Other,
            _ => Self::Unrecognized,
        }
    }
}
/// Chroma subsampling facts that constrain safe re-encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiChroma {
    /// 4:2:0 chroma sampling.
    Yuv420,
    /// 4:2:2 chroma sampling.
    Yuv422,
    /// 4:4:4 chroma sampling.
    Yuv444,
    /// Another sampling layout or an unknown layout.
    Other,
    /// A future SDK value that this binding cannot interpret.
    Unrecognized,
}
impl From<sdk::Chroma> for FfiChroma {
    fn from(value: sdk::Chroma) -> Self {
        match value {
            sdk::Chroma::Yuv420 => Self::Yuv420,
            sdk::Chroma::Yuv422 => Self::Yuv422,
            sdk::Chroma::Yuv444 => Self::Yuv444,
            sdk::Chroma::Other => Self::Other,
            _ => Self::Unrecognized,
        }
    }
}
/// Exact rational frame rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiFrameRate {
    /// Number of frames in the rational rate.
    pub numerator: u32,
    /// Number of seconds in the rational rate; valid probe rates are nonzero.
    pub denominator: u32,
}
impl From<sdk::FrameRate> for FfiFrameRate {
    fn from(v: sdk::FrameRate) -> Self {
        Self {
            numerator: v.numerator,
            denominator: v.denominator,
        }
    }
}
/// Video facts read by the exporter.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiVideoFacts {
    /// Detected video codec.
    pub codec: FfiVideoCoding,
    /// Coded image width in pixels.
    pub width: u32,
    /// Coded image height in pixels.
    pub height: u32,
    /// Displayed width in pixels after sample aspect ratio and rotation.
    pub display_width: u32,
    /// Displayed height in pixels after sample aspect ratio and rotation.
    pub display_height: u32,
    /// Clockwise display rotation: zero, 90, 180 or 270 degrees.
    pub rotation_degrees: u16,
    /// Average rational frame rate when stated by the stream.
    pub frame_rate: Option<FfiFrameRate>,
    /// Whether source frames have uneven presentation intervals.
    pub variable_frame_rate: bool,
    /// Bits per pixel component reported by the probe.
    pub bit_depth: u8,
    /// Source chroma sampling that a safe export must preserve.
    pub chroma: FfiChroma,
    /// Whether the transfer function is HDR, which the export must preserve or refuse.
    pub hdr: bool,
    /// Video bitrate in bits per second when stated by the container.
    pub bitrate_bps: Option<u64>,
}
impl From<sdk::VideoFacts> for FfiVideoFacts {
    fn from(v: sdk::VideoFacts) -> Self {
        Self {
            codec: v.codec.into(),
            width: v.width,
            height: v.height,
            display_width: v.display_width,
            display_height: v.display_height,
            rotation_degrees: v.rotation_degrees,
            frame_rate: v.frame_rate.map(Into::into),
            variable_frame_rate: v.variable_frame_rate,
            bit_depth: v.bit_depth,
            chroma: v.chroma.into(),
            hdr: v.hdr,
            bitrate_bps: v.bitrate_bps,
        }
    }
}
/// Audio facts read by the exporter.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiAudioFacts {
    /// Detected audio codec.
    pub codec: FfiAudioCoding,
    /// Number of audio channels.
    pub channels: u16,
    /// Samples per second per channel.
    pub sample_rate_hz: u32,
    /// Audio bitrate in bits per second when stated by the container.
    pub bitrate_bps: Option<u64>,
}
impl From<sdk::AudioFacts> for FfiAudioFacts {
    fn from(v: sdk::AudioFacts) -> Self {
        Self {
            codec: v.codec.into(),
            channels: v.channels,
            sample_rate_hz: v.sample_rate_hz,
            bitrate_bps: v.bitrate_bps,
        }
    }
}
/// The complete bounded probe facts used by the SDK planner.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiMediaFacts {
    /// Source duration in microseconds from its first presented frame or sample.
    pub duration_us: u64,
    /// Container classification used by the planner.
    pub container: FfiProbedContainer,
    /// First video stream that is not attached cover art, when present.
    pub video: Option<FfiVideoFacts>,
    /// Audio streams in their original order.
    pub audio: Vec<FfiAudioFacts>,
    /// Count of subtitle, data and attachment streams, excluding cover art.
    pub other_streams: u16,
    /// Ascending video keyframe positions in microseconds on the source timeline.
    pub keyframes_us: Vec<u64>,
    /// Encoded source length in bytes.
    pub size_bytes: u64,
}
impl From<&sdk::MediaFacts> for FfiMediaFacts {
    fn from(v: &sdk::MediaFacts) -> Self {
        Self {
            duration_us: v.duration_us,
            container: v.container.into(),
            video: v.video.map(Into::into),
            audio: v.audio.iter().copied().map(Into::into).collect(),
            other_streams: v.other_streams,
            keyframes_us: v.keyframes_us.to_vec(),
            size_bytes: v.size_bytes,
        }
    }
}
