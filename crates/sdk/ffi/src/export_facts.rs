//! Immutable typed probe facts; the native inspection remains the source for export planning.
use papo_sdk_ui::sdk;
/// Typed ProbedContainer from the media probe/planner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiProbedContainer {
    Mp4,
    Matroska,
    Other,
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
/// Typed VideoCoding from the media probe/planner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiVideoCoding {
    H264,
    Hevc,
    Vp8,
    Vp9,
    Av1,
    Other,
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
/// Typed AudioCoding from the media probe/planner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAudioCoding {
    Aac,
    Opus,
    Mp3,
    Vorbis,
    Flac,
    Pcm,
    Other,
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
/// Typed Chroma from the media probe/planner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiChroma {
    Yuv420,
    Yuv422,
    Yuv444,
    Other,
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
    pub numerator: u32,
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
    pub codec: FfiVideoCoding,
    pub width: u32,
    pub height: u32,
    pub display_width: u32,
    pub display_height: u32,
    pub rotation_degrees: u16,
    pub frame_rate: Option<FfiFrameRate>,
    pub variable_frame_rate: bool,
    pub bit_depth: u8,
    pub chroma: FfiChroma,
    pub hdr: bool,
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
    pub codec: FfiAudioCoding,
    pub channels: u16,
    pub sample_rate_hz: u32,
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
    pub duration_us: u64,
    pub container: FfiProbedContainer,
    pub video: Option<FfiVideoFacts>,
    pub audio: Vec<FfiAudioFacts>,
    pub other_streams: u16,
    pub keyframes_us: Vec<u64>,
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
