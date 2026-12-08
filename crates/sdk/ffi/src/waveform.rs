//! Bounded waveform reduction over native-decoded preview batches; decoding and playback stay native.

use std::sync::{Arc, Mutex};

use papo_sdk_ui as ui;

use crate::{
    error::FfiError,
    identity::{FfiAccountId, parse_uuid},
};

// A native decoder batches interleaved samples; a boundary call never carries a whole audio file.
const MAX_BATCH_SAMPLES: usize = 65_536;

/// Limits and shared layout choices for the native waveform adapter.
#[derive(Clone, uniffi::Record)]
pub struct FfiWaveformLimits {
    /// Fixed number of internal reduction windows, independent of decoded duration.
    pub windows: u64,
    /// Bar count for an ordinary audio file's inline player.
    pub audio_file_bars: u64,
    /// Maximum duration for ahead-of-playback waveform decoding, in milliseconds.
    pub max_ahead_duration_ms: u64,
    /// Interleaved float samples accepted in a single boundary call.
    pub max_batch_samples: u64,
    /// Maximum returned bar count; finer output adds no reducer resolution.
    pub max_output_bars: u64,
    /// Shared cache capacity for complete waveforms.
    pub cache_entries: u64,
}

/// Returns boundary budgets and the SDK's common waveform presentation constants.
#[uniffi::export]
#[must_use]
pub fn waveform_limits() -> FfiWaveformLimits {
    FfiWaveformLimits {
        windows: ui::WINDOWS as u64,
        audio_file_bars: ui::AUDIO_FILE_BARS as u64,
        max_ahead_duration_ms: ui::MAX_AHEAD_DURATION_MS,
        max_batch_samples: MAX_BATCH_SAMPLES as u64,
        max_output_bars: ui::WINDOWS as u64,
        cache_entries: ui::DEFAULT_CACHE_ENTRIES as u64,
    }
}

/// A fixed-memory shared reduction for one decoder and one channel format.
#[derive(uniffi::Object)]
pub struct FfiWaveformBuilder {
    channels: u16,
    inner: Mutex<Option<ui::WaveformBuilder>>,
}

#[uniffi::export]
impl FfiWaveformBuilder {
    /// Creates a reducer; expected length is in frames, each frame containing one sample per channel.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` when the channel count is zero.
    #[uniffi::constructor]
    pub fn new(channels: u16, expected_frames: Option<u64>) -> Result<Arc<Self>, FfiError> {
        if channels == 0 {
            return Err(FfiError::InvalidInput);
        }
        Ok(Arc::new(Self {
            channels,
            inner: Mutex::new(Some(ui::WaveformBuilder::new(expected_frames))),
        }))
    }

    /// Reduces one bounded interleaved batch immediately. Complete frames are required; the shared
    /// reducer clips samples outside ±1 and treats non-finite values as silence.
    ///
    /// # Errors
    /// Returns `InvalidInput` for a batch over the boundary limit or an incomplete
    /// interleaved frame, and `Closed` after this builder was finished or released.
    pub fn push(&self, samples: &[f32]) -> Result<(), FfiError> {
        if samples.len() > MAX_BATCH_SAMPLES
            || !samples.len().is_multiple_of(usize::from(self.channels))
        {
            return Err(FfiError::InvalidInput);
        }
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner
            .as_mut()
            .ok_or(FfiError::Closed)?
            .push(samples, self.channels);
        Ok(())
    }

    /// Returns a cheap immutable partial image; undecoded stretches remain unknown.
    ///
    /// # Errors
    /// Returns `FfiError::Closed` after this builder was finished or released.
    pub fn snapshot(&self) -> Result<Arc<FfiWaveform>, FfiError> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(Arc::new(FfiWaveform {
            inner: inner.as_ref().ok_or(FfiError::Closed)?.snapshot(),
        }))
    }

    /// Ends this reducer exactly once and returns a complete image, using the actual decoded length.
    ///
    /// # Errors
    /// Returns `FfiError::Closed` after a previous finish or release.
    pub fn finish(&self) -> Result<Arc<FfiWaveform>, FfiError> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .ok_or(FfiError::Closed)?;
        Ok(Arc::new(FfiWaveform {
            inner: inner.finish(),
        }))
    }

    /// Abandons a decoder's partial reduction without caching it. Idempotent.
    pub fn release(&self) {
        drop(
            self.inner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take(),
        );
    }
}

/// One immutable shared reduction; it never holds decoded audio samples.
#[derive(uniffi::Object)]
pub struct FfiWaveform {
    inner: ui::Waveform,
}

/// Ready-to-draw shared bars; an absent bar is still undecoded, while zero is known silence.
#[derive(Clone, uniffi::Record)]
pub struct FfiWaveformBars {
    /// Whether the source decoder reached its end.
    pub complete: bool,
    /// Relative loudness in 0…1, retaining unknown stretches.
    pub levels: Vec<Option<f32>>,
}

#[uniffi::export]
impl FfiWaveform {
    /// Samples the fixed reduction at the native layout's bar count, at most its 1,024 windows.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` if the requested bar count exceeds the shared window count.
    pub fn bars(&self, count: u32) -> Result<FfiWaveformBars, FfiError> {
        let count = count as usize;
        if count > ui::WINDOWS {
            return Err(FfiError::InvalidInput);
        }
        Ok(FfiWaveformBars {
            complete: self.inner.is_complete(),
            levels: self.inner.bars(count),
        })
    }
}

/// The shared bounded LRU, keyed by exact account and attachment. Only complete images are retained.
#[derive(uniffi::Object)]
pub struct FfiWaveformCache {
    inner: ui::WaveformCache,
}

fn key(account: FfiAccountId, attachment: &str) -> Result<ui::WaveformKey, FfiError> {
    Ok(ui::WaveformKey {
        account: account.try_into()?,
        attachment: parse_uuid(attachment)?,
    })
}

#[uniffi::export]
impl FfiWaveformCache {
    /// Creates the SDK default cache, bounded to 128 finished reductions.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: ui::WaveformCache::default(),
        })
    }

    /// Reads and touches only this account's attachment entry.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` for a malformed account or attachment identity.
    pub fn get(
        &self,
        account: FfiAccountId,
        attachment_id: &str,
    ) -> Result<Option<Arc<FfiWaveform>>, FfiError> {
        Ok(self
            .inner
            .get(key(account, attachment_id)?)
            .map(|inner| Arc::new(FfiWaveform { inner })))
    }

    /// Offers a reduction to the existing cache; shared policy ignores incomplete snapshots.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` for a malformed account or attachment identity.
    pub fn insert(
        &self,
        account: FfiAccountId,
        attachment_id: &str,
        waveform: &Arc<FfiWaveform>,
    ) -> Result<(), FfiError> {
        self.inner
            .insert(key(account, attachment_id)?, waveform.inner.clone());
        Ok(())
    }

    /// Forgets all reductions for an account when its native owner observes removal.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` if the account identity is malformed.
    pub fn forget_account(&self, account: FfiAccountId) -> Result<(), FfiError> {
        self.inner.forget_account(account.try_into()?);
        Ok(())
    }

    /// Returns the current bounded entry count.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.inner.len() as u64
    }

    /// Whether the shared cache currently holds no finished reduction.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}
