//! Exporting audio and video with the platform's media tools: what a probe reads from a source
//! (`facts`), and the port a platform implements to cut and re-encode (`port`;
//! `ClientConfig::media_exporter`, `FFmpeg` on the desktop). Pure Rust: no subprocess, codec
//! library or client UI type.
//!
//! Owns the contract between the SDK and an exporter. Leaves what to ask for to `video_plan`,
//! and running a job (its slot, scratch space, staging, cleaning, verification and admission)
//! to `outgoing::export`.

mod facts;
#[cfg(feature = "test-support")]
mod fake;
mod port;

#[cfg(feature = "test-support")]
pub use fake::{FakeJob, FakeMediaExporter};

pub use facts::{
    AudioCoding, AudioFacts, Chroma, FrameRate, MAX_KEYFRAMES, MediaFacts, ProbedContainer,
    VideoCoding, VideoFacts,
};
pub use port::{
    EncodeSettings, ExportCapabilities, ExportFailure, ExportJob, ExportKind, ExportProgress,
    ExportStop, ExportedFile, FrameCap, MAX_EXPORT_WORK_BYTES, MediaExporter, VideoRate,
};
