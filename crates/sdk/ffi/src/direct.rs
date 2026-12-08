//! Account-scoped direct rows and navigation candidates from the shared current SDK projections.
use crate::{
    error::FfiError, identity::FfiAccountId, session::FfiSession, subscription::PullStream,
};
use papo_sdk_ui as ui;
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// Account-scoped direct-conversation row in shared activity order.
#[derive(Clone, uniffi::Record)]
pub struct FfiDirectMessageItem {
    /// Exact source account; never inferred from UI selection.
    pub account: FfiAccountId,
    /// Backend direct-conversation UUID within that account.
    pub channel_id: String,
    /// Connection epoch to revalidate before acting on this row.
    pub generation: u64,
    /// Backend peer UUID.
    pub user_id: String,
    /// Confirmed peer username, when known.
    pub username: Option<String>,
    /// Confirmed peer nickname, when supplied.
    pub nickname: Option<String>,
    /// Exact backend activity timestamp, falling back to creation as the SDK does.
    pub activity_at: String,
}
impl From<&ui::DirectMessageItem> for FfiDirectMessageItem {
    fn from(value: &ui::DirectMessageItem) -> Self {
        Self {
            account: value.id.account.into(),
            channel_id: value.id.channel.to_string(),
            generation: value.generation.get(),
            user_id: value.user.to_string(),
            username: value.username.clone(),
            nickname: value.nickname.clone(),
            activity_at: value.activity_at.clone(),
        }
    }
}
crate::list_diff::define_list_diff!(FfiDirectMessageDiff, FfiDirectMessageItem);
/// Atomic initial unified direct-conversation list.
#[derive(Clone, uniffi::Record)]
pub struct FfiDirectMessageSnapshot {
    /// Initial shared projection sequence.
    pub version: u64,
    /// Rows in shared activity order, carrying their source accounts.
    pub items: Vec<FfiDirectMessageItem>,
}
/// One ordered change to the unified direct-conversation list.
#[derive(Clone, uniffi::Record)]
pub struct FfiDirectMessageUpdate {
    /// Sequence after applying this batch.
    pub version: u64,
    /// Sequential edits; removal affects only the original account rows.
    pub diffs: Vec<FfiDirectMessageDiff>,
}
/// Pull-driven unified list over explicitly supplied account incarnations.
#[derive(uniffi::Object)]
pub struct FfiDirectMessageSubscription {
    initial: FfiDirectMessageSnapshot,
    stream: PullStream<ui::DirectMessageUpdate>,
}
#[uniffi::export]
impl FfiDirectMessageSubscription {
    /// Returns one coherent image of this shared projection.
    pub fn snapshot(&self) -> FfiDirectMessageSnapshot {
        self.initial.clone()
    }
    /// Awaits the next shared publication; cancellation and source closure end this observer.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiDirectMessageUpdate>, FfiError> {
        Ok(self
            .stream
            .next()
            .await?
            .map(|value| FfiDirectMessageUpdate {
                version: value.version,
                diffs: value
                    .diffs
                    .into_iter()
                    .map(|diff| FfiDirectMessageDiff::map(diff, |item| item.as_ref().into()))
                    .collect(),
            }))
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        self.stream.close();
    }
}
/// Explicit account set and native ordering; recreate this observation when that set changes.
#[uniffi::export]
#[must_use]
pub fn observe_direct_messages(
    sessions: &[Arc<FfiSession>],
) -> Arc<FfiDirectMessageSubscription> {
    let value = ui::DirectMessageService::new(
        sessions
            .iter()
            .map(|session| session.inner.clone())
            .collect(),
    )
    .subscribe();
    Arc::new(FfiDirectMessageSubscription {
        initial: FfiDirectMessageSnapshot {
            version: value.version,
            items: value
                .snapshot
                .iter()
                .map(|item| item.as_ref().into())
                .collect(),
        },
        stream: PullStream::new(value.stream),
    })
}
/// Shared filtered candidate for opening a direct conversation.
#[derive(Clone, uniffi::Record)]
pub struct FfiDirectCandidate {
    /// Source account for the explicit navigation or create operation.
    pub account: FfiAccountId,
    /// Exact backend person UUID.
    pub user_id: String,
    /// Shared resolved display name.
    pub name: String,
    /// Confirmed username for disambiguation, when supplied.
    pub username: Option<String>,
}
/// Concrete shared navigation target; presentation never grants access.
#[derive(Clone, uniffi::Enum)]
pub enum FfiJumpKind {
    /// An admitted server channel.
    Channel {
        /// Backend channel UUID in the candidate's source account.
        channel_id: String,
    },
    /// An existing direct conversation and its peer.
    Direct {
        /// Backend direct-conversation UUID in the candidate's source account.
        channel_id: String,
        /// Backend person UUID of the conversation peer.
        peer_id: String,
    },
    /// A person who can be selected before opening a direct conversation.
    Person {
        /// Backend person UUID in the candidate's source account.
        user_id: String,
    },
    /// The candidate's source server without a specific channel or person.
    Server,
}
/// A shared bounded navigation candidate; it conveys no read acknowledgment.
#[derive(Clone, uniffi::Record)]
pub struct FfiJumpTarget {
    /// Exact source account for navigation.
    pub account: FfiAccountId,
    /// Concrete channel, direct, person or server target.
    pub kind: FfiJumpKind,
    /// Shared resolved label.
    pub name: String,
    /// Optional username used to disambiguate a person.
    pub username: Option<String>,
}

fn images(sessions: &[Arc<FfiSession>]) -> Vec<(sdk::AccountId, Arc<sdk::ResourceSnapshot>)> {
    let mut seen = std::collections::BTreeSet::new();
    sessions
        .iter()
        .filter_map(|session| {
            if session.inner.is_closed() || !seen.insert(session.inner.account()) {
                return None;
            }
            let source = session.inner.subscribe_resources();
            Some((session.inner.account(), Arc::clone(&source.borrow())))
        })
        .collect()
}
/// Ranked candidates with backend identity, blocking, banning and self exclusion shared with Desktop.
#[uniffi::export]
#[must_use]
pub fn direct_candidates(sessions: &[Arc<FfiSession>], query: &str) -> Vec<FfiDirectCandidate> {
    let images = images(sessions);
    let refs: Vec<_> = images
        .iter()
        .map(|(account, image)| (*account, image.as_ref()))
        .collect();
    ui::direct_candidates(&refs, query)
        .into_iter()
        .map(|value| FfiDirectCandidate {
            account: value.account.into(),
            user_id: value.user.to_string(),
            name: value.name,
            username: value.username,
        })
        .collect()
}
/// Shared bounded Ctrl+K/search targets; no network, navigation or read acknowledgement occurs.
#[uniffi::export]
#[must_use]
pub fn jump_targets(sessions: &[Arc<FfiSession>], query: &str) -> Vec<FfiJumpTarget> {
    let images = images(sessions);
    let refs: Vec<_> = images
        .iter()
        .map(|(account, image)| (*account, image.as_ref()))
        .collect();
    ui::jump_targets(&refs, query)
        .into_iter()
        .map(|value| FfiJumpTarget {
            account: value.account.into(),
            kind: match value.kind {
                ui::JumpKind::Channel { channel } => FfiJumpKind::Channel {
                    channel_id: channel.to_string(),
                },
                ui::JumpKind::Direct { channel, peer } => FfiJumpKind::Direct {
                    channel_id: channel.to_string(),
                    peer_id: peer.to_string(),
                },
                ui::JumpKind::Person { user } => FfiJumpKind::Person {
                    user_id: user.to_string(),
                },
                ui::JumpKind::Server => FfiJumpKind::Server,
            },
            name: value.name,
            username: value.username,
        })
        .collect()
}
