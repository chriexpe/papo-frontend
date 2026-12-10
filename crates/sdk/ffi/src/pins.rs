//! Original channel pin capability and its shared immutable list, with deterministic observation release.
use crate::{
    error::FfiError,
    history_records::{FfiHistoryClosedReason, FfiTimelineError},
    identity::parse_uuid,
    message::FfiMessage,
    message_source::FfiSourceMessageSubscription,
    observation::Observations,
    session::FfiSession,
    subscription::PullStream,
};
use papo_sdk_ui as ui;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;
/// Shared pin evidence; an unknown list is never coerced to an empty list.
#[derive(Clone, uniffi::Enum)]
pub enum FfiPinsState {
    /// No complete admitted pin list is available yet.
    Unknown,
    /// A complete admitted list, including a confirmed empty list.
    Known {
        /// Original pinned message payloads in shared order.
        messages: Vec<Arc<FfiMessage>>,
    },
}
fn pins(value: Option<&imbl::Vector<Arc<papo_sdk_ui::sdk::Message>>>) -> FfiPinsState {
    value.map_or(FfiPinsState::Unknown, |values| FfiPinsState::Known {
        messages: values
            .iter()
            .map(|value| FfiMessage::from_arc(Arc::clone(value)))
            .collect(),
    })
}
/// One shared pin update or terminal channel revocation.
#[derive(Clone, uniffi::Enum)]
pub enum FfiPinsEvent {
    /// Replace the complete pin evidence with this shared publication.
    Update {
        /// New known or explicitly unknown pin evidence.
        state: FfiPinsState,
    },
    /// This channel capability was terminally revoked.
    Closed {
        /// Exact shared account or channel revocation reason.
        reason: FfiHistoryClosedReason,
    },
}
/// Atomic pin baseline and the original SDK event stream.
#[derive(uniffi::Object)]
pub struct FfiPinsSubscription {
    initial: FfiPinsState,
    stream: Arc<PullStream<ui::PinsEvent>>,
}
#[uniffi::export]
impl FfiPinsSubscription {
    /// Returns one coherent image of this shared projection.
    #[must_use]
    pub fn snapshot(&self) -> FfiPinsState {
        self.initial.clone()
    }
    /// Awaits the next shared publication; cancellation and source closure end this observer.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiPinsEvent>, FfiError> {
        Ok(self.stream.next().await?.map(|value| match value {
            ui::PinsEvent::Update(value) => FfiPinsEvent::Update {
                state: pins(value.as_ref()),
            },
            ui::PinsEvent::Closed(reason) => FfiPinsEvent::Closed {
                reason: reason.into(),
            },
            _ => FfiPinsEvent::Closed {
                reason: FfiHistoryClosedReason::Other,
            },
        }))
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        self.stream.close();
    }
}
struct State {
    inner: Option<ui::ChannelPins>,
    observers: Observations,
}
/// Revocable original channel-pin capability, independent of timeline windows.
#[derive(uniffi::Object)]
pub struct FfiPins {
    state: Mutex<State>,
    cancel: CancellationToken,
}
impl FfiPins {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn inner(&self) -> Result<ui::ChannelPins, FfiTimelineError> {
        self.lock().inner.clone().ok_or(FfiTimelineError::Released)
    }
}
#[uniffi::export]
impl FfiPins {
    /// Retains the displayed message's original history source independently of panel release.
    /// Pin removal alone does not revoke the message; deletion and account/channel closure do.
    ///
    /// # Errors
    /// Returns `Released` after panel release, or the shared original-source validation error.
    pub async fn observe_source_message(
        &self,
        message: Arc<FfiMessage>,
    ) -> Result<Arc<FfiSourceMessageSubscription>, FfiTimelineError> {
        let observer = self
            .inner()?
            .observe_message(Arc::clone(&message.inner))
            .await?;
        Ok(FfiSourceMessageSubscription::new(observer))
    }

    /// Captures the current shared image together with its subsequent observation.
    ///
    /// # Errors
    /// Returns `Released` if this owner was released, or the shared channel-access
    /// or session failure if the original pin observation cannot be opened.
    pub async fn subscribe(&self) -> Result<Arc<FfiPinsSubscription>, FfiTimelineError> {
        let inner = self.inner()?;
        let value = tokio::select! { biased; () = self.cancel.cancelled() => return Err(FfiTimelineError::Released), value = inner.subscribe() => value? };
        let initial = pins(value.pins.as_ref());
        let stream = Arc::new(PullStream::new(value.stream));
        let mut state = self.lock();
        if state.inner.is_none() {
            return Err(FfiTimelineError::Released);
        }
        state.observers.register(&stream);
        Ok(Arc::new(FfiPinsSubscription { initial, stream }))
    }
    /// Requests one shared refresh while retaining original channel revocation rules.
    ///
    /// # Errors
    /// Returns `Released` after release, or the shared access, session or request
    /// failure when this channel's pin evidence cannot be refreshed.
    pub async fn refresh(&self) -> Result<(), FfiTimelineError> {
        let inner = self.inner()?;
        tokio::select! { biased; () = self.cancel.cancelled() => Err(FfiTimelineError::Released), result = inner.refresh() => result.map_err(Into::into) }
    }
    /// Cancels in-flight work and every opened pin observation; idempotent.
    pub fn release(&self) {
        self.cancel.cancel();
        let mut state = self.lock();
        state.observers.cancel();
        state.inner = None;
    }
}
impl Drop for FfiPins {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
#[uniffi::export]
impl FfiSession {
    /// Opens the original shared pin capability for this exact account and channel.
    ///
    /// # Errors
    /// Returns `InvalidInput` for a malformed channel UUID, or the SDK history/session
    /// failure if the original account cannot open this channel capability.
    pub async fn open_pins(&self, channel_id: String) -> Result<Arc<FfiPins>, FfiTimelineError> {
        let channel = parse_uuid(&channel_id).map_err(|_| FfiTimelineError::InvalidInput)?;
        let inner = ui::ChannelPins::open(&self.inner, channel).await?;
        Ok(Arc::new(FfiPins {
            state: Mutex::new(State {
                inner: Some(inner),
                observers: Observations::default(),
            }),
            cancel: CancellationToken::new(),
        }))
    }
}
