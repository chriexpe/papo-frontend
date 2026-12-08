//! Original-message reactor lists delegate page ordering, filtering and counts to SDK UI.

use std::sync::{Arc, Mutex};

use papo_sdk_ui as ui;
use papo_sdk_ui::sdk;

use crate::{
    error::FfiError,
    identity::parse_uuid,
    message::FfiMessage,
    message_presentation::FfiReactionChip,
    operation_interactions::{FfiReactorPage, ReactorSource},
    reaction_records::FfiReactionEmoji,
    session::FfiSession,
};

#[cfg(test)]
mod tests;

/// One person in the shared reactor order, including their loaded reaction identities.
#[derive(Clone, uniffi::Record)]
pub struct FfiReactor {
    /// Backend person UUID for the same account as this reducer.
    pub user_id: String,
    /// Loaded emoji in the shared per-person order.
    pub emoji: Vec<FfiReactionEmoji>,
    /// Whether this row represents the source account itself.
    pub you: bool,
}

/// Shared reactor rows and pagination demand for one optional emoji filter.
#[derive(Clone, uniffi::Record)]
pub struct FfiReactorsView {
    /// Shared self-first ordering, filtered and deduplicated by the Rust reducer.
    pub rows: Vec<FfiReactor>,
    /// More raw backend pages are needed to satisfy the original confirmed chip totals.
    pub wants_more: bool,
    /// The last accepted backend page proved exhaustion.
    pub exhausted: bool,
}

struct ReactorState {
    reducer: ui::Reactors,
    chips: Vec<ui::ReactionChip>,
    started: bool,
    next: Option<Arc<()>>,
}

/// One native reactor panel, bound to its original account, generation and message.
#[derive(uniffi::Object)]
pub struct FfiReactors {
    source: ReactorSource,
    state: Mutex<Option<ReactorState>>,
}

impl FfiReactors {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<ReactorState>> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[uniffi::export]
impl FfiReactors {
    /// Applies the next original ascending page to the existing shared reducer.
    ///
    /// The first page must have no predecessor; later pages must use the exact continuation
    /// returned by the previously applied page. No grouped response is reconstructed from
    /// mutable foreign records, and no pagination request is dispatched by this method.
    /// # Errors
    /// Rejects release, original-account revocation, stale generations, another message,
    /// descending order, duplicate pages and pages outside the accepted continuation chain.
    pub fn push(&self, page: &Arc<FfiReactorPage>) -> Result<(), FfiError> {
        self.source.validate()?;
        page.source.validate()?;
        if page.source.session.account() != self.source.session.account()
            || page.source.channel != self.source.channel
            || page.source.message != self.source.message
            || page.source.order != sdk::HistoryOrder::Asc
        {
            return Err(FfiError::InvalidInput);
        }
        if page.source.generation != self.source.generation {
            return Err(FfiError::Superseded);
        }
        let mut owner = self.lock();
        let state = owner.as_mut().ok_or(FfiError::Closed)?;
        if (state.started && state.next.is_none())
            || !same_cursor(state.next.as_ref(), page.previous.as_ref())
        {
            return Err(FfiError::InvalidInput);
        }
        state.reducer.push(&page.inner);
        state.started = true;
        state.next = page
            .next
            .as_ref()
            .map(|cursor| Arc::clone(&cursor.identity));
        Ok(())
    }

    /// Reads the shared rows, exhaustion and filtered pagination demand together.
    ///
    /// Reopen this reducer when its confirmed message chips change, as required by the shared
    /// `Reactors` contract. Native code only supplies the selected filter and renders these rows.
    /// # Errors
    /// Returns release, original-account revocation, stale generation or malformed emoji identity.
    pub fn snapshot(&self, filter: Option<FfiReactionEmoji>) -> Result<FfiReactorsView, FfiError> {
        self.source.validate()?;
        let filter = filter.map(TryInto::try_into).transpose()?;
        let owner = self.lock();
        let state = owner.as_ref().ok_or(FfiError::Closed)?;
        Ok(FfiReactorsView {
            rows: state
                .reducer
                .rows(filter.as_ref())
                .into_iter()
                .map(|row| FfiReactor {
                    user_id: row.user.to_string(),
                    emoji: row.emoji.into_iter().map(Into::into).collect(),
                    you: row.you,
                })
                .collect(),
            wants_more: state.reducer.wants_more(filter.as_ref(), &state.chips),
            exhausted: state.reducer.exhausted(),
        })
    }

    /// Releases loaded reducer rows and continuation ownership. Idempotent.
    pub fn release(&self) {
        *self.lock() = None;
    }
}

fn same_cursor(expected: Option<&Arc<()>>, actual: Option<&Arc<()>>) -> bool {
    match (expected, actual) {
        (None, None) => true,
        (Some(expected), Some(actual)) => Arc::ptr_eq(expected, actual),
        _ => false,
    }
}

#[uniffi::export]
impl FfiSession {
    /// Opens the shared reducer for the exact displayed message and its confirmed reaction chips.
    ///
    /// Supply chips from that message's shared presentation. The original message supplies
    /// channel/message identity, this session supplies account identity, and the reducer owns
    /// all self-first ordering, page folding, filtering and pagination-demand policy.
    /// # Errors
    /// Returns closure or a missing/malformed message, channel or custom emoji identity.
    pub fn open_reactors(
        &self,
        message: &Arc<FfiMessage>,
        chips: Vec<FfiReactionChip>,
    ) -> Result<Arc<FfiReactors>, FfiError> {
        self.ensure_open()?;
        let channel = parse_uuid(
            message
                .inner
                .channel_id
                .as_deref()
                .ok_or(FfiError::InvalidInput)?,
        )?;
        let message = parse_uuid(message.inner.id.as_deref().ok_or(FfiError::InvalidInput)?)?;
        let chips = chips
            .into_iter()
            .map(|chip| {
                Ok(ui::ReactionChip {
                    emoji: chip.emoji.try_into()?,
                    count: chip.count,
                    mine: chip.mine,
                    waiting: chip.waiting,
                })
            })
            .collect::<Result<Vec<_>, FfiError>>()?;
        Ok(Arc::new(FfiReactors {
            source: ReactorSource {
                session: self.inner.clone(),
                generation: self.inner.generation(),
                channel,
                message,
                order: sdk::HistoryOrder::Asc,
            },
            state: Mutex::new(Some(ReactorState {
                reducer: ui::Reactors::new(self.inner.account().user(), &chips),
                chips,
                started: false,
                next: None,
            })),
        }))
    }
}
