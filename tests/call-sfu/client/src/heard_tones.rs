//! What a call played, as tones: in how many buffers each frequency is heard, and how strong
//! on average. The screen-audio proof's measure (`screen_audio_proof.rs`); each participant
//! sends a tone of its own, a multiple of 100 Hz, which one 10 ms buffer tells apart exactly.

use super::{Result, tone};

/// A tone this strong in a buffer is heard; `tone`'s scale, as the other proofs use it.
const HEARD: f64 = 100.0;
/// Distance to each tone's two flanking unused bins (sent tones sit 400 Hz apart: 500, 900,
/// 1300, 1700 Hz, so `hz ± 200` are always unused in what the listener receives). Checking both
/// flanking bins avoids a single-bin sinc null from a brief discontinuity in another tone.
const FLANK_HZ: f64 = 200.0;
/// How far above its flanking unused bins a heard tone stands.
const CLEAR: f64 = 4.0;
/// Most buffers carry a tone that is heard (opus and the mixer's first buffers aside).
const MOSTLY: f64 = 0.8;
/// A tone that isn't heard shows in no more buffers than this.
const NEVER: f64 = 0.02;

/// What the listener's call played over some buffers: for each tone, how strong on average and
/// in what share of buffers it was heard.
pub(super) struct Heard {
    pub(super) buffers: Vec<Vec<i16>>,
}

impl Heard {
    pub(super) fn level(&self, frequency_hz: f64) -> f64 {
        let total: f64 = self
            .buffers
            .iter()
            .map(|samples| tone(samples, frequency_hz))
            .sum();
        total / f64::from(u32::try_from(self.buffers.len()).unwrap_or(1).max(1))
    }

    pub(super) fn share(&self, frequency_hz: f64) -> f64 {
        let heard = self
            .buffers
            .iter()
            .filter(|samples| {
                // A click or a concealed loss spreads across frequencies (a single unused bin
                // can still land on a sinc null of a truncated lower tone); a real tone stands
                // above both of its flanking unused bins.
                let level = tone(samples, frequency_hz);
                let flank = tone(samples, frequency_hz - FLANK_HZ)
                    .max(tone(samples, frequency_hz + FLANK_HZ));
                level > HEARD && level > CLEAR * flank
            })
            .count();
        f64::from(u32::try_from(heard).unwrap_or(0))
            / f64::from(u32::try_from(self.buffers.len()).unwrap_or(1).max(1))
    }

    pub(super) fn expect(&self, step: &str, heard: &[f64], silent: &[f64]) -> Result {
        for &hz in heard {
            let share = self.share(hz);
            if share < MOSTLY {
                return Err(format!("{step}: {hz} Hz heard in only {share:.2} of buffers").into());
            }
        }
        for &hz in silent {
            let share = self.share(hz);
            if share > NEVER {
                return Err(format!("{step}: {hz} Hz heard in {share:.2} of buffers").into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_buffer(frequency_hz: f64, amplitude: f64, active_samples: usize) -> Vec<i16> {
        (0..480)
            .map(|i| {
                if i < active_samples {
                    let phase =
                        std::f64::consts::TAU * frequency_hz * f64::from(i as u16) / 48_000.0;
                    (amplitude * phase.sin()) as i16
                } else {
                    0
                }
            })
            .collect()
    }

    #[test]
    fn flanking_bins_reject_truncated_other_tone_but_still_catch_half_buffer_leak() {
        // A 500 Hz tone truncated at 7 ms (336/480 samples) hits a sinc null at 1500 Hz while
        // spilling ~120 into 1300 Hz; flanking bins (1100 and 1500 Hz) reject it.
        let truncated_500 = Heard {
            buffers: vec![sine_buffer(500.0, 5000.0, 336)],
        };
        assert_eq!(truncated_500.share(1300.0), 0.0);

        // Real partial leaks of 1300 Hz are still detected cleanly: both at 5 ms (240 samples,
        // sinc null at ±200 Hz) and at 6 ms (288 samples, non-zero flanking bins).
        for active_samples in [240, 288] {
            let leak_1300 = Heard {
                buffers: vec![sine_buffer(1300.0, 5000.0, active_samples)],
            };
            assert_eq!(leak_1300.share(1300.0), 1.0);
        }
    }
}
