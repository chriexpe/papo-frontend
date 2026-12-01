//! What the send-rate owner (`send_rate.rs`) asks of the camera, applied: the size and rate its
//! line sends at, and suspension when the budget can't carry even the lowest step. Suspension is
//! the network's decision, not the person's: the camera stays on (no `voice_camera`, no offer),
//! the capture and any preview stay open, and only the line's arm comes off, until the budget
//! comes back and a keyframe restarts the picture. It never applies before the server announces
//! the publication (`confirmation.rs`): its frames must reach the server for the offer to carry
//! the line and for the server to announce it.

use super::Camera;
use crate::send_rate::{CameraTarget, Size};
use std::time::{Duration, Instant};

/// How long the encoder's output is counted over before its rate is known.
const MEASURE_WINDOW: Duration = Duration::from_secs(2);

/// The camera's congestion state.
#[derive(Default)]
pub(super) struct Congestion {
    /// The size and bitrate last asked for, for the next line made.
    pub target: Option<(Size, u32)>,
    /// The budget can't carry the camera: nothing is sent.
    pub suspended: bool,
    /// Where the current measurement window started: when, and the bytes counted by then.
    window: Option<(Instant, u64)>,
    /// The encoder's output over the last full window, in bits per second.
    measured_bps: Option<u32>,
}

impl Camera {
    /// The source size of a camera the person publishes, while its capture is open: what the
    /// send-rate owner fits.
    pub fn sending_source(&self) -> Option<Size> {
        if !self.publish {
            return None;
        }
        self.capture.as_ref().map(|open| open.capture.size())
    }

    /// Applies the owner's `target`; returns whether suspension changed, so the camera must be
    /// reconciled (attached again, or detached).
    pub fn apply(&mut self, target: CameraTarget) -> bool {
        match target {
            CameraTarget::Send { size, bitrate_bps } => {
                self.congestion.target = Some((size, bitrate_bps));
                if let Some(line) = self.line.as_mut() {
                    line.retarget(size, bitrate_bps);
                }
                std::mem::take(&mut self.congestion.suspended)
            }
            // A publication's frames go out whatever the budget until the server announces it.
            CameraTarget::Suspended if !self.confirmed() => false,
            CameraTarget::Suspended => !std::mem::replace(&mut self.congestion.suspended, true),
        }
    }

    /// Whether the budget can't carry the camera now: nothing is sent.
    pub fn suspended(&self) -> bool {
        self.congestion.suspended
    }

    /// What the encoder put out over the last full measurement window, in bits per second;
    /// `None` while it isn't sending or no window has completed.
    pub fn encoded_bps(&mut self, now: Instant) -> Option<u32> {
        let attached = self
            .capture
            .as_ref()
            .is_some_and(|open| open.capture.publishing());
        let (Some(line), true) = (self.line.as_ref(), attached) else {
            self.congestion.window = None;
            self.congestion.measured_bps = None;
            return None;
        };
        let bytes = line.encoded_bytes();
        match self.congestion.window {
            Some((since, counted)) if now.duration_since(since) >= MEASURE_WINDOW => {
                let seconds = now.duration_since(since).as_secs_f64();
                let bits = bytes.saturating_sub(counted) as f64 * 8.0;
                // Non-negative and far below u32::MAX.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let measured = (bits / seconds) as u32;
                self.congestion.measured_bps = Some(measured);
                self.congestion.window = Some((now, bytes));
            }
            Some(_) => {}
            None => self.congestion.window = Some((now, bytes)),
        }
        self.congestion.measured_bps
    }
}
