//! What the send-rate owner (`send_rate.rs`) asks of a publication, applied: the size and rate its
//! line sends at, and suspension when the budget can't carry even the lowest step. Suspension is
//! the network's decision, not the person's: the publication stays on (no intent change, no
//! offer), its source stays open, and only the feed comes off the line, until the budget comes
//! back and a keyframe restarts the picture. It never applies before the server announces
//! the publication (`confirmation.rs`): its frames must reach the server for the offer to carry
//! the line and for the server to announce it.

use super::Publication;
use crate::send_rate::{Size, VideoTarget};
use std::time::{Duration, Instant};

/// How long the encoder's output is counted over before its rate is known.
const MEASURE_WINDOW: Duration = Duration::from_secs(2);

/// A publication's congestion state.
#[derive(Default)]
pub(super) struct Congestion {
    /// The size, frame rate and bitrate last asked for, for the next line made.
    pub target: Option<(Option<Size>, Option<u32>, u32)>,
    /// The budget can't carry the publication: nothing is sent.
    pub suspended: bool,
    /// Where the current measurement window started: when, and the bytes counted by then.
    window: Option<(Instant, u64)>,
    /// The encoder's output over the last full window, in bits per second.
    measured_bps: Option<u32>,
}

impl Publication {
    /// Applies the owner's `target`; returns whether suspension changed, so the publication must
    /// be reconciled (attached again, or detached).
    pub fn apply(&mut self, target: VideoTarget) -> bool {
        match target {
            VideoTarget::Send {
                size,
                frames_per_second,
                bitrate_bps,
            } => {
                self.congestion.target = Some((size, frames_per_second, bitrate_bps));
                if let Some(line) = self.line.as_mut() {
                    line.retarget(size, frames_per_second, bitrate_bps);
                }
                std::mem::take(&mut self.congestion.suspended)
            }
            // A publication's frames go out whatever the budget until the server announces it.
            VideoTarget::Suspended if !self.confirmed() => false,
            VideoTarget::Suspended => !std::mem::replace(&mut self.congestion.suspended, true),
        }
    }

    /// Whether the budget can't carry the publication now: nothing is sent.
    pub fn suspended(&self) -> bool {
        self.congestion.suspended
    }

    /// What the encoder put out over the last full measurement window, in bits per second;
    /// `None` while it isn't sending (`feeding` false) or no window has completed.
    pub fn encoded_bps(&mut self, now: Instant, feeding: bool) -> Option<u32> {
        let (Some(line), true) = (self.line.as_ref(), feeding) else {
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
