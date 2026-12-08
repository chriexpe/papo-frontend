//! Current shared presence and typing, preserving unknown evidence and account generation.
use crate::{error::FfiError, identity::parse_uuid, session::FfiSession, subscription::PullStream};
use papo_sdk_ui as ui;
use std::sync::Arc;

/// Known shared presence state; absence is represented separately.
#[derive(Clone, uniffi::Enum)]
pub enum FfiPresenceMark {
    /// Available under current shared presence evidence.
    Available,
    /// Away under current shared presence evidence.
    Away,
    /// Busy under current shared presence evidence.
    Busy,
    /// Known offline; distinct from absent evidence.
    Offline,
    /// A future presence mark this binding cannot classify.
    Unknown,
}
impl From<ui::PresenceMark> for FfiPresenceMark {
    fn from(value: ui::PresenceMark) -> Self {
        match value {
            ui::PresenceMark::Available => Self::Available,
            ui::PresenceMark::Away => Self::Away,
            ui::PresenceMark::Busy => Self::Busy,
            ui::PresenceMark::Offline => Self::Offline,
            _ => Self::Unknown,
        }
    }
}
/// Known live activity for one explicitly requested person.
#[derive(Clone, uniffi::Record)]
pub struct FfiPersonActivity {
    /// Exact backend person UUID.
    pub user_id: String,
    /// Absent when no reliable presence evidence exists; absence is not Offline.
    pub presence: Option<FfiPresenceMark>,
    /// Current shared status text, when present.
    pub status_phrase: Option<String>,
}
/// One currently typing person admitted by the shared activity service.
#[derive(Clone, uniffi::Record)]
pub struct FfiTypingItem {
    /// Exact backend person UUID.
    pub user_id: String,
    /// Confirmed custom typing phrase, when present.
    pub phrase: Option<String>,
}
/// Current typing people for one channel.
#[derive(Clone, uniffi::Record)]
pub struct FfiChannelTyping {
    /// Exact backend channel UUID.
    pub channel_id: String,
    /// Shared live typing rows in their current order.
    pub people: Vec<FfiTypingItem>,
}
/// One immutable account activity image projected to visible people.
#[derive(Clone, uniffi::Record)]
pub struct FfiActivityView {
    /// Original activity connection epoch.
    pub generation: u64,
    /// Whether this image carries current connected activity.
    pub live: bool,
    /// Whether complete initial presence evidence is available.
    pub presence_known: bool,
    /// Only the people requested by the native view.
    pub people: Vec<FfiPersonActivity>,
    /// Current typing rows grouped by channel.
    pub typing: Vec<FfiChannelTyping>,
}
/// Immutable activity image. Native virtualized views request only people they display.
#[derive(uniffi::Object)]
pub struct FfiActivitySnapshot {
    inner: ui::AccountActivity,
}
#[uniffi::export]
impl FfiActivitySnapshot {
    /// Reads one coherent view, using SDK rules for absent people and known offline status.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` if any requested person identifier is not a UUID.
    pub fn view(&self, user_ids: Vec<String>) -> Result<FfiActivityView, FfiError> {
        let people = user_ids
            .into_iter()
            .map(|user_id| {
                let id = parse_uuid(&user_id)?;
                Ok(FfiPersonActivity {
                    user_id,
                    presence: self.inner.presence_mark(id).map(Into::into),
                    status_phrase: self.inner.status_phrase(id).map(str::to_owned),
                })
            })
            .collect::<Result<_, FfiError>>()?;
        Ok(FfiActivityView {
            generation: self.inner.generation.get(),
            live: self.inner.live,
            presence_known: self.inner.presence_known,
            people,
            typing: self
                .inner
                .typing
                .iter()
                .map(|(channel, people)| FfiChannelTyping {
                    channel_id: channel.to_string(),
                    people: people
                        .iter()
                        .map(|person| FfiTypingItem {
                            user_id: person.user.to_string(),
                            phrase: person.phrase.clone(),
                        })
                        .collect(),
                })
                .collect(),
        })
    }
}
/// Pull observation over one atomic shared activity image and its changes.
#[derive(uniffi::Object)]
pub struct FfiActivitySubscription {
    initial: Arc<FfiActivitySnapshot>,
    stream: PullStream<ui::AccountActivity>,
}
#[uniffi::export]
impl FfiActivitySubscription {
    /// Returns one coherent image of this shared projection.
    pub fn snapshot(&self) -> Arc<FfiActivitySnapshot> {
        Arc::clone(&self.initial)
    }
    /// Awaits the next shared publication; cancellation and source closure end this observer.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<Arc<FfiActivitySnapshot>>, FfiError> {
        Ok(self
            .stream
            .next()
            .await?
            .map(|inner| Arc::new(FfiActivitySnapshot { inner })))
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        self.stream.close();
    }
}
#[uniffi::export]
impl FfiSession {
    /// Observes this account's shared live presence and typing evidence.
    #[must_use]
    pub fn observe_activity(&self) -> Arc<FfiActivitySubscription> {
        let value = ui::ActivityService::new(self.inner.clone()).subscribe();
        Arc::new(FfiActivitySubscription {
            initial: Arc::new(FfiActivitySnapshot {
                inner: value.snapshot,
            }),
            stream: PullStream::new(value.stream),
        })
    }
    /// Reports a best-effort typing start on this session's current online connection.
    /// The SDK coalesces pending starts on that connection without durable work or replay
    /// across reconnects. The backend checks the channel's read permission.
    ///
    /// # Errors
    /// Returns invalid-input errors for malformed channel identifiers, `Closed` for a retired
    /// session, or `Superseded` if no current online connection exists or its epoch changes.
    pub fn report_typing(&self, channel_id: &str) -> Result<(), FfiError> {
        ui::ActivityService::new(self.inner.clone())
            .report_typing(parse_uuid(channel_id)?)
            .map_err(Into::into)
    }
}
