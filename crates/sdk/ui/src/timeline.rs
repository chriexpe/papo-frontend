//! Independent observable channel windows over public SDK history/read APIs; transport and durable policy stay in core.

mod actions;
mod echoes;
mod message_source;
mod opening;
mod paging;
mod state;
mod subscription;
pub use paging::TimelinePage;

use crate::timeline_item::{
    ReplyOriginal, TimelineDirection, TimelineItem, UtcOffset, UtcOffsetProvider,
};
use eyeball_im::VectorDiff;
use futures_util::Stream;
use imbl::Vector;
use opening::Opening;
use papo_sdk::{
    Generation, HistoryClosedReason, HistoryCursor, HistoryError, HistoryHandle, ReadingError,
    Session, Uuid,
};
use state::WindowState;
use std::{
    pin::Pin,
    sync::{Arc, Mutex},
};

#[cfg(test)]
mod tests;

/// Per-window configuration. UTC is the default; clients can supply their own historical offsets.
#[derive(Clone)]
pub struct TimelineConfig {
    /// Initial and subsequent page size, in messages, from 1 through 100.
    pub page_size: u8,
    /// Maximum queued batches per subscriber before one coherent Reset; default 64.
    pub subscriber_capacity: usize,
    /// Offset by message timestamp, never by wall-clock now.
    pub offset_provider: Arc<dyn UtcOffsetProvider>,
}

impl Default for TimelineConfig {
    fn default() -> Self {
        Self {
            page_size: 30,
            subscriber_capacity: 64,
            offset_provider: Arc::new(|_| UtcOffset::default()),
        }
    }
}

/// Sanitized window failures; clients translate these statuses rather than displaying diagnostics.
#[derive(Debug)]
#[non_exhaustive]
pub enum TimelineError {
    /// Canonical history, generation or storage failure.
    History(HistoryError),
    /// Durable reading policy or upload-admission failure.
    Reading(ReadingError),
    /// Durable outgoing state failed to load.
    Outgoing(papo_sdk::OutgoingError),
    /// Exact cursor lacked a valid timestamp or UUID.
    InvalidCursor,
    /// Page size or queue capacity was zero or outside the protocol limit.
    InvalidConfig,
    /// The configured timezone cannot represent this exact message instant.
    TimeZoneRange,
    /// The displayed window version or generation is no longer current.
    StaleSnapshot,
    /// The exact focused target was absent, deleted, or outside the server's returned neighborhood;
    /// or an anchor opened by ID is not cached and cannot be found without a GET-by-ID route.
    FocusMissing,
    /// An anchor opened by ID is known deleted in this cache incarnation.
    AnchorDeleted,
    /// A cached anchor lies further back than a live window reaches; open it focused instead.
    AnchorTooFar,
    /// Lifecycle revocation is terminal for this window.
    Closed(HistoryClosedReason),
    /// Publication version cannot advance safely.
    VersionExhausted,
    /// A page in this direction is already in flight.
    Busy,
    /// An in-flight hourglass seek was cancelled cleanly.
    Cancelled,
}
impl std::fmt::Display for TimelineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::History(error) => error.fmt(f),
            Self::Reading(error) => error.fmt(f),
            Self::Outgoing(error) => error.fmt(f),
            _ => f.write_str("timeline operation rejected"),
        }
    }
}
impl std::error::Error for TimelineError {}
impl From<HistoryError> for TimelineError {
    fn from(error: HistoryError) -> Self {
        Self::History(error)
    }
}
impl From<ReadingError> for TimelineError {
    fn from(error: ReadingError) -> Self {
        Self::Reading(error)
    }
}
impl From<papo_sdk::InvalidMessageKey> for TimelineError {
    fn from(_: papo_sdk::InvalidMessageKey) -> Self {
        Self::InvalidCursor
    }
}

/// A complete window transition. Apply every diff in order before recording its version/generation.
#[derive(Clone)]
pub struct TimelineUpdate {
    /// New window version after the complete batch.
    pub version: u64,
    /// Connection generation of this window's raw history.
    pub generation: Generation,
    /// Identity-preserving edits, or one Reset after overflow/coalesced source versions.
    pub diffs: Vec<VectorDiff<Arc<TimelineItem>>>,
}

/// Every active subscription receives one terminal typed close, then ends permanently.
#[derive(Clone)]
#[non_exhaustive]
pub enum TimelineEvent {
    /// One atomic batch advancing this window's version and generation.
    Update(TimelineUpdate),
    /// Terminal account/channel revocation; no later batch can revive this subscription.
    Closed(HistoryClosedReason),
}

/// Pull-driven bounded window updates; no dedicated task or runtime is created.
pub type TimelineStream = Pin<Box<dyn Stream<Item = TimelineEvent> + Send>>;

/// Baseline and registration captured under one window lock, after observing current SDK state.
pub struct TimelineSubscription {
    /// Version represented by `items`.
    pub version: u64,
    /// Generation captured with that same version.
    pub generation: Generation,
    /// View-ready items in ascending chronological order.
    pub items: Vector<Arc<TimelineItem>>,
    /// Strictly subsequent window changes, followed by typed closure.
    pub stream: TimelineStream,
}

/// One window; cloning shares its bounds. Open another handle for independent pagination.
/// All handles for an account/channel read the same canonical SDK state.
#[derive(Clone)]
pub struct Timeline {
    pub(crate) inner: Arc<Owner>,
}

pub(crate) struct Owner {
    pub(crate) session: Session,
    pub(crate) history: HistoryHandle,
    config: TimelineConfig,
    observer: papo_sdk::ReadingObserver,
    state: Mutex<WindowState>,
    reading: Mutex<crate::timeline_reading::ReadingOverlay>,
}

impl Owner {
    fn lock(&self) -> std::sync::MutexGuard<'_, WindowState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn reading_lock(
        &self,
    ) -> std::sync::MutexGuard<'_, crate::timeline_reading::ReadingOverlay> {
        self.reading
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn refresh_reading(&self) -> Result<(), TimelineError> {
        let mut overlay = self.reading_lock();
        overlay.refresh(&self.session, self.history.channel())
    }

    pub(crate) fn record_exposed_and_refresh(
        &self,
        exposed: Option<papo_sdk::MessageKey>,
    ) -> Result<(), TimelineError> {
        let mut overlay = self.reading_lock();
        overlay.record_exposed(&self.session, self.history.channel(), exposed)
    }
}

impl Timeline {
    /// Open a live window whose newest bound follows future messages. Fetching never acknowledges.
    /// # Errors
    /// Returns invalid configuration, revoked/unverified history, transport or storage failures.
    pub async fn live(
        session: Session,
        channel: Uuid,
        config: TimelineConfig,
    ) -> Result<Self, TimelineError> {
        Self::open(session, channel, Opening::Live, config).await
    }

    /// Open a live window that also reaches back to `anchor` (a saved `ReadingPosition`'s
    /// `message_id`), a message in this channel's cache once the newest page is fetched, at most
    /// 20 pages behind the newest cached message. The window spans up to one page older than the
    /// anchor through the newest message, every cached message between included, and follows new
    /// messages as [`Timeline::live`] does; a cached anchor proves no continuity, so unknown
    /// coverage between shows as gaps. The anchor is checked at open: like any message it can be
    /// deleted afterwards, and then leaves the window. Fetching never acknowledges, and no outcome
    /// changes the saved reading position.
    /// # Errors
    /// `AnchorTooFar` for a cached anchor further back (open it with [`Timeline::focused_at`]),
    /// `AnchorDeleted` for one known deleted, `FocusMissing` for one not cached; otherwise as `live`.
    pub async fn live_at(
        session: Session,
        channel: Uuid,
        anchor: Uuid,
        config: TimelineConfig,
    ) -> Result<Self, TimelineError> {
        Self::open(session, channel, Opening::LiveAt(anchor), config).await
    }

    /// Open a bounded focused neighborhood around `anchor`, a message in this channel's cache once
    /// the newest page is fetched, however far back: the restoration path for a saved reading
    /// position [`Timeline::live_at`] cannot reach. Like [`Timeline::focused`] it never follows
    /// new messages; the client opens a live window when the reader goes to the newest.
    /// # Errors
    /// `AnchorDeleted` for an anchor known deleted, `FocusMissing` for one not cached; otherwise
    /// as `focused`.
    pub async fn focused_at(
        session: Session,
        channel: Uuid,
        anchor: Uuid,
        config: TimelineConfig,
    ) -> Result<Self, TimelineError> {
        Self::open(session, channel, Opening::FocusedAt(anchor), config).await
    }

    /// Open an independent focused neighborhood from an exact pin, reply or search cursor.
    /// Detached payloads alone never become chronological coverage or read acknowledgements.
    /// # Errors
    /// Returns invalid cursor/configuration, missing focused target or canonical history failures.
    pub async fn focused(
        session: Session,
        channel: Uuid,
        cursor: HistoryCursor,
        config: TimelineConfig,
    ) -> Result<Self, TimelineError> {
        Self::open(session, channel, Opening::Focused(cursor), config).await
    }

    async fn open(
        session: Session,
        channel: Uuid,
        opening: Opening,
        config: TimelineConfig,
    ) -> Result<Self, TimelineError> {
        if config.page_size == 0 || config.page_size > 100 || config.subscriber_capacity == 0 {
            return Err(TimelineError::InvalidConfig);
        }
        if let Opening::Focused(cursor) = &opening {
            papo_sdk::MessageKey::from_cursor(cursor)?;
        }
        let history = session.history(channel).await?;
        let opening::Loaded {
            messages,
            subscription,
        } = opening::load(&history, &opening, config.page_size).await?;
        let live = opening.is_live();
        let reading = session.subscribe_reading();
        let catch_up = session.subscribe_catch_up();
        let observer = session.reading_observer();
        // A catalog that can't be followed leaves `:name:` as text; the window still opens.
        let emoji_updates = session.emoji_catalog().subscribe().await.ok();
        let mut state = WindowState::new(
            subscription,
            reading.clone(),
            messages,
            live,
            Some(session.account()),
            channel,
            emoji_updates,
            &config,
        )?;
        // Every window draws pending edits and deletions; only a live one draws echoes.
        state.outgoing = Some(
            session
                .outgoing()
                .subscribe()
                .await
                .map_err(TimelineError::Outgoing)?,
        );
        state.refresh(&config)?;
        // The anchor must still be held once its pages are in: a deletion or an eviction may
        // have landed while they were fetched.
        if let Some(anchor) = opening.anchor() {
            match state.raw.locate(anchor)? {
                papo_sdk::LocatedMessage::Held { .. } => {}
                papo_sdk::LocatedMessage::Deleted => return Err(TimelineError::AnchorDeleted),
                papo_sdk::LocatedMessage::Unknown => return Err(TimelineError::FocusMissing),
            }
        }
        let reading_overlay = crate::timeline_reading::ReadingOverlay::new(
            &session,
            channel,
            Arc::clone(&state.raw),
            state.history.clone(),
            catch_up,
        )?;
        Ok(Self {
            inner: Arc::new(Owner {
                session,
                history,
                config,
                observer,
                state: Mutex::new(state),
                reading: Mutex::new(reading_overlay),
            }),
        })
    }

    /// What message `id` of this channel is, as history knows it now: held (with its parsed
    /// content), deleted, or unknown. Never fetched. For a composer restoring a reply whose
    /// original may be outside the window.
    /// # Errors
    /// Returns typed closure, lifecycle or invalid history key failures.
    pub fn original(&self, id: Uuid) -> Result<ReplyOriginal, TimelineError> {
        let mut state = self.inner.lock();
        state.refresh(&self.inner.config)?;
        state.original(id)
    }

    /// Report only message IDs actually visible in this exact window baseline, paired with scroll
    /// continuity. Clients must not call while backgrounded or covered.
    /// The SDK acknowledges only after its FULL durable commit; this never marks unseen rows read.
    /// # Errors
    /// Returns stale view stamps, invalid visible IDs, lifecycle or durable reading failures.
    pub async fn report_visible(
        &self,
        version: u64,
        generation: Generation,
        ids: &[Uuid],
        continuity: papo_sdk::VisibilityContinuity,
    ) -> Result<(), TimelineError> {
        let (history_version, max_reported) = {
            let mut state = self.inner.lock();
            state.refresh(&self.inner.config)?;
            if state.publisher.version != version || state.publisher.generation != generation {
                return Err(TimelineError::StaleSnapshot);
            }
            let mut max_reported: Option<papo_sdk::MessageKey> = None;
            for id in ids {
                let Some(message) =
                    state
                        .publisher
                        .items
                        .iter()
                        .find_map(|item| match item.as_ref() {
                            TimelineItem::Message {
                                id: current,
                                message,
                                ..
                            } if current == id => Some(message),
                            _ => None,
                        })
                else {
                    return Err(TimelineError::StaleSnapshot);
                };
                let point = papo_sdk::MessageKey::from_message(message)?;
                max_reported = Some(max_reported.map_or(point, |current| current.max(point)));
            }
            (state.raw.version, max_reported)
        };
        self.inner
            .observer
            .report_visible(
                self.inner.history.channel(),
                generation,
                history_version,
                ids,
                continuity,
            )
            .await?;
        self.inner.lock().refresh(&self.inner.config)?;
        self.inner.record_exposed_and_refresh(max_reported)?;
        Ok(())
    }
}
