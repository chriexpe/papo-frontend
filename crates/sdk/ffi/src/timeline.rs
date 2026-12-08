//! Exact-session timeline capabilities and cancellable observations; SDK owns history and reading.

use std::sync::{Arc, Mutex};

use papo_sdk_ui as ui;
use papo_sdk_ui::sdk;
use tokio_util::sync::CancellationToken;

use crate::{
    error::FfiError,
    history_records::{FfiHistoryClosedReason, FfiHistoryCursor, FfiTimelineError},
    identity::parse_uuid,
    observation::Observations,
    session::FfiSession,
    subscription::PullStream,
    timeline_config::FfiTimelineConfig,
    timeline_records::{
        FfiHistoryGap, FfiReplyOriginal, FfiTimelineDiff, FfiTimelineDirection, FfiTimelineEvent,
        FfiTimelineItem, FfiTimelinePage, FfiTimelineSnapshot, FfiTimelineStamp,
    },
};

pub(crate) struct TimelineOwner {
    pub(crate) timeline: Option<ui::Timeline>,
    pub(crate) observations: Observations,
}

/// One independent SDK history window. Release retires every observation opened from it.
#[derive(uniffi::Object)]
pub struct FfiTimeline {
    pub(crate) state: Mutex<TimelineOwner>,
    pub(crate) identity: Arc<()>,
    pub(crate) cancel: CancellationToken,
}

impl FfiTimeline {
    pub(crate) fn wrap(timeline: ui::Timeline) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(TimelineOwner {
                timeline: Some(timeline),
                observations: Observations::default(),
            }),
            identity: Arc::new(()),
            cancel: CancellationToken::new(),
        })
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, TimelineOwner> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn inner(&self) -> Result<ui::Timeline, FfiTimelineError> {
        self.lock()
            .timeline
            .clone()
            .ok_or(FfiTimelineError::Released)
    }
}

/// Whether the current visible report continues scrolling or follows a discontinuous jump.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiVisibilityContinuity {
    /// Continuous scrolling in this window.
    Continuous,
    /// Initial exposure or a jump, including search, restore and catch-up navigation.
    Discontinuous,
}

/// Initial image plus the SDK's bounded ordered stream. One `next` may run at a time.
#[derive(uniffi::Object)]
pub struct FfiTimelineSubscription {
    initial: FfiTimelineSnapshot,
    identity: Arc<()>,
    stream: Arc<PullStream<ui::TimelineEvent>>,
}

#[uniffi::export]
impl FfiTimelineSubscription {
    /// Atomic initial rows and evidence captured with stream registration.
    #[must_use]
    pub fn snapshot(&self) -> FfiTimelineSnapshot {
        self.initial.clone()
    }

    /// Waits for one SDK batch or typed terminal event. Cancellation of this await consumes no later batch.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiTimelineEvent>, FfiError> {
        Ok(self.stream.next().await?.map(|event| match event {
            ui::TimelineEvent::Update(update) => FfiTimelineEvent::Update {
                stamp: Arc::new(FfiTimelineStamp {
                    owner: Arc::clone(&self.identity),
                    version: update.version,
                    generation: update.generation,
                }),
                diffs: update
                    .diffs
                    .into_iter()
                    .map(|diff| {
                        FfiTimelineDiff::map(diff, |item| FfiTimelineItem::from(item.as_ref()))
                    })
                    .collect(),
            },
            ui::TimelineEvent::Closed(reason) => FfiTimelineEvent::Closed {
                reason: reason.into(),
            },
            _ => FfiTimelineEvent::Closed {
                reason: FfiHistoryClosedReason::Other,
            },
        }))
    }

    /// Deterministically drops the Rust subscription and wakes a pending `next`.
    pub fn cancel(&self) {
        self.stream.close();
    }
}

#[uniffi::export]
impl FfiTimeline {
    /// Registers an atomic initial image and the existing SDK bounded stream.
    ///
    /// # Errors
    /// Returns `Released` after explicit release, or the shared window/access failure
    /// if the timeline can no longer provide an admitted publication.
    pub fn subscribe(&self) -> Result<Arc<FfiTimelineSubscription>, FfiTimelineError> {
        let mut owner = self.lock();
        let timeline = owner.timeline.as_ref().ok_or(FfiTimelineError::Released)?;
        let subscription = timeline.subscribe()?;
        let initial = FfiTimelineSnapshot {
            stamp: Arc::new(FfiTimelineStamp {
                owner: Arc::clone(&self.identity),
                version: subscription.version,
                generation: subscription.generation,
            }),
            items: subscription
                .items
                .iter()
                .map(|item| item.as_ref().into())
                .collect(),
        };
        let stream = Arc::new(PullStream::new(subscription.stream));
        owner.observations.register(&stream);
        Ok(Arc::new(FfiTimelineSubscription {
            initial,
            identity: Arc::clone(&self.identity),
            stream,
        }))
    }

    /// Extends this window only. Loading rows and final messages arrive through its observation.
    ///
    /// # Errors
    /// Returns `Released` after release, `Busy` for an existing page operation, or the
    /// shared history, access, request or publication failure for this exact window.
    pub async fn paginate(
        &self,
        direction: FfiTimelineDirection,
    ) -> Result<FfiTimelinePage, FfiTimelineError> {
        let timeline = self.inner()?;
        tokio::select! {
            biased;
            () = self.cancel.cancelled() => Err(FfiTimelineError::Released),
            result = timeline.paginate(direction.into()) => result.map(Into::into).map_err(Into::into),
        }
    }

    /// Fills a displayed gap. The SDK rejects stale or unrelated boundaries.
    ///
    /// # Errors
    /// Returns `Released` after release or the shared stale-gap, invalid-cursor,
    /// history/access or request failure if this window cannot fill the supplied gap.
    pub async fn fill_gap(&self, gap: FfiHistoryGap) -> Result<FfiTimelinePage, FfiTimelineError> {
        let timeline = self.inner()?;
        let gap = sdk::HistoryGap {
            cursor: gap.cursor.into(),
            order: match gap.direction {
                FfiTimelineDirection::Older => sdk::HistoryOrder::Desc,
                FfiTimelineDirection::Newer => sdk::HistoryOrder::Asc,
            },
        };
        tokio::select! {
            biased;
            () = self.cancel.cancelled() => Err(FfiTimelineError::Released),
            result = timeline.fill_gap(&gap) => result.map(Into::into).map_err(Into::into),
        }
    }

    /// Reports only rows actually exposed by a resumed, uncovered native owner.
    ///
    /// Evidence must be the stamp applied with these rows, not a freshly fetched stamp. Stale
    /// publications and another window's stamp are rejected. A cancelled await does not undo
    /// a durable commit already admitted by the SDK.
    ///
    /// # Errors
    /// Returns `StaleSnapshot` for unrelated or superseded evidence, `InvalidInput`
    /// for malformed message UUIDs, `Released` after release, or the shared visible-report,
    /// read-persistence or account/channel failure.
    pub async fn report_visible(
        &self,
        stamp: Arc<FfiTimelineStamp>,
        message_ids: Vec<String>,
        continuity: FfiVisibilityContinuity,
    ) -> Result<(), FfiTimelineError> {
        if !Arc::ptr_eq(&stamp.owner, &self.identity) {
            return Err(FfiTimelineError::StaleSnapshot);
        }
        let ids = message_ids
            .iter()
            .map(|id| parse_uuid(id))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| FfiTimelineError::InvalidInput)?;
        let timeline = self.inner()?;
        let continuity = match continuity {
            FfiVisibilityContinuity::Continuous => sdk::VisibilityContinuity::Continuous,
            FfiVisibilityContinuity::Discontinuous => sdk::VisibilityContinuity::Discontinuous,
        };
        tokio::select! {
            biased;
            () = self.cancel.cancelled() => Err(FfiTimelineError::Released),
            result = timeline.report_visible(stamp.version, stamp.generation, &ids, continuity) => result.map_err(Into::into),
        }
    }

    /// Looks up an original in this account's canonical history without fetching or inferring deletion.
    ///
    /// # Errors
    /// Returns `InvalidInput` for a malformed message UUID, `Released` after release,
    /// or the shared history/access failure for this exact window.
    pub fn original(&self, message_id: &str) -> Result<FfiReplyOriginal, FfiTimelineError> {
        let id = parse_uuid(message_id).map_err(|_| FfiTimelineError::InvalidInput)?;
        self.inner()?
            .original(id)
            .map(Into::into)
            .map_err(Into::into)
    }

    /// Releases this window, its observation queues and in-flight navigation. Idempotent.
    pub fn release(&self) {
        self.cancel.cancel();
        let mut owner = self.lock();
        owner.observations.cancel();
        owner.timeline = None;
    }
}

impl Drop for FfiTimeline {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Explicit opening mode. Cached anchors and detached exact cursors retain different guarantees.
#[derive(Clone, uniffi::Enum)]
pub enum FfiTimelineOpen {
    /// Latest history, following new messages.
    Live,
    /// Live window reaching a cached anchor, within the SDK's live restoration bound.
    LiveAt {
        /// Cached backend message UUID to restore within the live window.
        message_id: String,
    },
    /// Focused window around a cached anchor, even when it lies further back.
    FocusedAt {
        /// Cached backend message UUID to place in its own focused window.
        message_id: String,
    },
    /// Focused context from an exact search/pin/reply cursor.
    Focused {
        /// Exact unrounded timestamp and message UUID ordering cursor.
        cursor: FfiHistoryCursor,
    },
}

#[uniffi::export]
impl FfiSession {
    /// Opens against this exact session capability, never a subsequently restored replacement.
    ///
    /// # Errors
    /// Returns typed identity/configuration/timezone errors, cached-anchor failures
    /// for restoration modes, or the shared history, outgoing, access and account-lifetime failure.
    pub async fn open_timeline(
        &self,
        channel_id: String,
        opening: FfiTimelineOpen,
        config: FfiTimelineConfig,
    ) -> Result<Arc<FfiTimeline>, FfiTimelineError> {
        let channel = parse_uuid(&channel_id).map_err(|_| FfiTimelineError::InvalidInput)?;
        let config: ui::TimelineConfig = config.try_into()?;
        let session = self.inner.clone();
        let timeline = match opening {
            FfiTimelineOpen::Live => ui::Timeline::live(session, channel, config).await?,
            FfiTimelineOpen::LiveAt { message_id } => {
                ui::Timeline::live_at(
                    session,
                    channel,
                    parse_uuid(&message_id).map_err(|_| FfiTimelineError::InvalidInput)?,
                    config,
                )
                .await?
            }
            FfiTimelineOpen::FocusedAt { message_id } => {
                ui::Timeline::focused_at(
                    session,
                    channel,
                    parse_uuid(&message_id).map_err(|_| FfiTimelineError::InvalidInput)?,
                    config,
                )
                .await?
            }
            FfiTimelineOpen::Focused { cursor } => {
                ui::Timeline::focused(session, channel, cursor.into(), config).await?
            }
        };
        Ok(FfiTimeline::wrap(timeline))
    }
}
