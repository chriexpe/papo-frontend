//! Independent reading overlays and cancellable catch-up navigation; no row rebuilds or read inference.

use std::sync::Arc;

use papo_sdk_ui as ui;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::{
    error::FfiError,
    history_records::{FfiHistoryClosedReason, FfiHistoryCursor, FfiTimelineError},
    observation::CancelObservation,
    subscription::PullStream,
    timeline::FfiTimeline,
    timeline_config::FfiTimelineConfig,
};

/// A durable skipped interval's current visible boundaries and seek state.
#[derive(Clone, uniffi::Record)]
pub struct FfiTimelineCatchUp {
    /// Exclusive lower anchor, if known.
    pub start_after_id: Option<String>,
    /// First proven unread foreign message once the prefix is contiguous.
    pub start_target_id: Option<String>,
    /// Exclusive upper boundary.
    pub end_before_id: String,
    /// The unloaded prefix requires pagination before its first unread message is known.
    pub needs_history: bool,
    /// An SDK catch-up seek is currently active.
    pub seeking: bool,
}

/// The SDK's two-step arrival navigation and count, independent of unread badges.
#[derive(Clone, uniffi::Record)]
pub struct FfiTimelineArrivals {
    /// Unexposed foreign arrivals behind this viewport.
    pub count: u64,
    /// First navigation stop, when known.
    pub oldest_unseen: Option<FfiHistoryCursor>,
    /// Second navigation stop, when known.
    pub live_head: Option<FfiHistoryCursor>,
}

/// Reading state changes independently of message list publication.
#[derive(Clone, uniffi::Record)]
pub struct FfiTimelineReadingState {
    /// Reading-overlay publication sequence.
    pub version: u64,
    /// Underlying connection epoch.
    pub generation: u64,
    /// Current skipped interval, if any.
    pub catch_up: Option<FfiTimelineCatchUp>,
    /// Current live arrivals and navigation targets.
    pub arrivals: FfiTimelineArrivals,
}

impl From<ui::TimelineReadingState> for FfiTimelineReadingState {
    fn from(value: ui::TimelineReadingState) -> Self {
        Self {
            version: value.version,
            generation: value.generation.get(),
            catch_up: value.catch_up.map(|interval| FfiTimelineCatchUp {
                start_after_id: interval.start_after_id.map(|id| id.to_string()),
                start_target_id: interval.start_target_id.map(|id| id.to_string()),
                end_before_id: interval.end_before_id.to_string(),
                needs_history: interval.needs_history,
                seeking: interval.seeking,
            }),
            arrivals: FfiTimelineArrivals {
                count: value.arrivals.count,
                oldest_unseen: value.arrivals.oldest_unseen.as_ref().map(Into::into),
                live_head: value.arrivals.live_head.as_ref().map(Into::into),
            },
        }
    }
}

/// One reading-overlay image or a typed terminal closure.
#[derive(Clone, uniffi::Enum)]
pub enum FfiTimelineReadingEvent {
    /// Updated overlay state; it does not replace timeline rows.
    Update {
        /// Coherent catch-up and arrival state from one shared publication.
        state: FfiTimelineReadingState,
    },
    /// Revoked account/channel capability.
    Closed {
        /// Exact shared reason this account or channel capability ended.
        reason: FfiHistoryClosedReason,
    },
}

/// Independent, bounded reading observation for one exact timeline window.
#[derive(uniffi::Object)]
pub struct FfiTimelineReadingSubscription {
    initial: FfiTimelineReadingState,
    stream: Arc<PullStream<ui::TimelineReadingEvent>>,
}

#[uniffi::export]
impl FfiTimelineReadingSubscription {
    /// Returns the atomic baseline captured with the stream.
    #[must_use]
    pub fn snapshot(&self) -> FfiTimelineReadingState {
        self.initial.clone()
    }

    /// Waits for a coalesced overlay update without touching the message list.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiTimelineReadingEvent>, FfiError> {
        Ok(self.stream.next().await?.map(|event| match event {
            ui::TimelineReadingEvent::Update(state) => FfiTimelineReadingEvent::Update {
                state: state.into(),
            },
            ui::TimelineReadingEvent::Closed(reason) => FfiTimelineReadingEvent::Closed {
                reason: reason.into(),
            },
            _ => FfiTimelineReadingEvent::Closed {
                reason: FfiHistoryClosedReason::Other,
            },
        }))
    }

    /// Drops observation immediately, including an unpolled queue.
    pub fn cancel(&self) {
        self.stream.close();
    }
}

/// One cancel-on-release catch-up seek. The underlying SDK seek is consumed exactly once.
#[derive(uniffi::Object)]
pub struct FfiCatchUpSeek {
    seek: Mutex<Option<ui::CatchUpSeek>>,
    cancel: CancellationToken,
}

impl CancelObservation for FfiCatchUpSeek {
    fn cancel_observation(&self) {
        self.cancel();
    }
}

#[uniffi::export]
impl FfiCatchUpSeek {
    /// Resolves the missing prefix and opens the SDK's focused window at its proven start.
    ///
    /// # Errors
    /// Returns `Cancelled` after cancellation or a previous finish, `Busy` for a
    /// concurrent finish admission, or the shared seek, history/access and request failure.
    pub async fn finish(&self) -> Result<Arc<FfiTimeline>, FfiTimelineError> {
        if self.cancel.is_cancelled() {
            return Err(FfiTimelineError::Cancelled);
        }
        let seek = self
            .seek
            .try_lock()
            .map_err(|_| FfiTimelineError::Busy)?
            .take()
            .ok_or(FfiTimelineError::Cancelled)?;
        tokio::select! {
            biased;
            () = self.cancel.cancelled() => Err(FfiTimelineError::Cancelled),
            result = seek.finish() => result.map(FfiTimeline::wrap).map_err(Into::into),
        }
    }

    /// Stops pagination and drops retained native state; never clears the durable interval.
    pub fn cancel(&self) {
        self.cancel.cancel();
        if let Ok(mut seek) = self.seek.try_lock() {
            *seek = None;
        }
    }
}

impl Drop for FfiCatchUpSeek {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

#[uniffi::export]
impl FfiTimeline {
    /// Observes catch-up and arrivals independently of message item diffs.
    ///
    /// # Errors
    /// Returns `Released` after window release or the shared history/publication
    /// failure if this window can no longer publish reading evidence.
    pub fn subscribe_reading(
        &self,
    ) -> Result<Arc<FfiTimelineReadingSubscription>, FfiTimelineError> {
        let mut owner = self.lock();
        let subscription = owner
            .timeline
            .as_ref()
            .ok_or(FfiTimelineError::Released)?
            .subscribe_reading()?;
        let stream = Arc::new(PullStream::new(subscription.stream));
        owner.observations.register(&stream);
        Ok(Arc::new(FfiTimelineReadingSubscription {
            initial: subscription.state.into(),
            stream,
        }))
    }

    /// Starts a cancellable hourglass operation using the SDK's existing coverage algorithm.
    ///
    /// # Errors
    /// Returns configuration/timezone errors, `Released` after window release, or
    /// the shared catch-up eligibility, access or already-active seek failure.
    pub fn seek_catch_up(
        &self,
        config: FfiTimelineConfig,
    ) -> Result<Arc<FfiCatchUpSeek>, FfiTimelineError> {
        let config = config.try_into()?;
        let mut owner = self.lock();
        let seek = owner
            .timeline
            .as_ref()
            .ok_or(FfiTimelineError::Released)?
            .seek_catch_up(config)?;
        let handle = Arc::new(FfiCatchUpSeek {
            seek: Mutex::new(Some(seek)),
            cancel: CancellationToken::new(),
        });
        owner.observations.register_owner(&handle);
        Ok(handle)
    }

    /// Explicitly clears the interval after the native user's deliberate action.
    /// Cancelling the await does not roll back a commit already admitted by the SDK.
    ///
    /// # Errors
    /// Returns `Released` after window release or the shared reading-persistence,
    /// history/access or account-lifetime failure if the clear cannot be committed.
    pub async fn clear_catch_up(&self) -> Result<(), FfiTimelineError> {
        self.inner()?.clear_catch_up().await.map_err(Into::into)
    }
}
