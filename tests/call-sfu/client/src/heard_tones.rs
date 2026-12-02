//! What a call played, as tones: in how many buffers each frequency is heard, and how strong
//! on average. The screen-audio proof's measure (`screen_audio_proof.rs`); each participant
//! sends a tone of its own, a multiple of 100 Hz, which one 10 ms buffer tells apart exactly.

use super::{Result, tone};

/// A tone this strong in a buffer is heard; `tone`'s scale, as the other proofs use it.
const HEARD: f64 = 100.0;
/// A frequency no participant sends, to tell a tone from a click.
const UNUSED_HZ: f64 = 1500.0;
/// How far above the unused frequency a heard tone stands.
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
                // A click or a concealed loss spreads over every frequency, the bin nobody
                // sends included; a tone stands above it.
                let level = tone(samples, frequency_hz);
                level > HEARD && level > CLEAR * tone(samples, UNUSED_HZ)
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
