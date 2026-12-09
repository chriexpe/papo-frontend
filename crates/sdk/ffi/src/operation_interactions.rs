//! Confirmed pins and exact opaque reactor pagination from the original account generation.

use crate::{
    error::FfiError,
    identity::FfiAccountId,
    identity::parse_uuid,
    operation_result::{FfiOperationError, FfiOperationResult, FfiOperationValue},
    operation_wire::FfiMessageReactionGroup,
    operations::FfiOperations,
};
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// Backend chronological tuple order for a reactor query and all its continuation pages.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiHistoryOrder {
    /// Oldest reaction tuple first.
    Ascending,
    /// Newest reaction tuple first.
    Descending,
}
impl From<FfiHistoryOrder> for sdk::HistoryOrder {
    fn from(value: FfiHistoryOrder) -> Self {
        match value {
            FfiHistoryOrder::Ascending => Self::Asc,
            FfiHistoryOrder::Descending => Self::Desc,
        }
    }
}
/// Opaque original SDK cursor retaining account, message, order and source-generation evidence.
#[derive(uniffi::Object)]
pub struct FfiReactorCursor {
    inner: sdk::operations::interactions::ReactorCursor,
}

/// Original account, message and pagination context retained outside foreign records.
pub(crate) struct ReactorSource {
    pub(crate) session: sdk::Session,
    pub(crate) generation: sdk::Generation,
    pub(crate) channel: sdk::Uuid,
    pub(crate) message: sdk::Uuid,
    pub(crate) order: sdk::HistoryOrder,
}

impl ReactorSource {
    pub(crate) fn validate(&self) -> Result<(), FfiError> {
        self.session.current(sdk::Generated {
            generation: self.generation,
            value: (),
        })?;
        Ok(())
    }
}

/// Original bounded SDK page with exact message ownership and continuation provenance.
#[derive(uniffi::Object)]
pub struct FfiReactorPage {
    pub(crate) inner: sdk::operations::interactions::ReactorPage,
    pub(crate) source: ReactorSource,
    /// The cursor this page was asked with; the shared reducer checks the continuation.
    pub(crate) previous: Option<sdk::operations::interactions::ReactorCursor>,
    pub(crate) next: Option<Arc<FfiReactorCursor>>,
}

/// Display fields for one original backend reaction-user page.
#[derive(Clone, uniffi::Record)]
pub struct FfiReactorPageView {
    /// Original account supplying this page.
    pub account: FfiAccountId,
    /// Exact SDK result generation.
    pub generation: u64,
    /// Original backend channel UUID.
    pub channel_id: String,
    /// Original backend message UUID.
    pub message_id: String,
    /// Requested raw tuple order, retained for every continuation.
    pub order: FfiHistoryOrder,
    /// Typed reaction groups in this page.
    pub groups: Vec<FfiMessageReactionGroup>,
    /// Original SDK continuation, absent when no next page was proven.
    pub next: Option<Arc<FfiReactorCursor>>,
}

impl FfiReactorPage {
    pub(crate) fn new(
        inner: sdk::operations::interactions::ReactorPage,
        source: ReactorSource,
        previous: Option<sdk::operations::interactions::ReactorCursor>,
    ) -> Self {
        let next = inner
            .next
            .clone()
            .map(|inner| Arc::new(FfiReactorCursor { inner }));
        Self {
            inner,
            source,
            previous,
            next,
        }
    }
}

#[uniffi::export]
impl FfiReactorPage {
    /// Reads immutable fields together; the original page is retained for the shared reducer.
    #[must_use]
    pub fn snapshot(&self) -> FfiReactorPageView {
        FfiReactorPageView {
            account: self.source.session.account().into(),
            generation: self.source.generation.get(),
            channel_id: self.source.channel.to_string(),
            message_id: self.source.message.to_string(),
            order: if self.source.order == sdk::HistoryOrder::Asc {
                FfiHistoryOrder::Ascending
            } else {
                FfiHistoryOrder::Descending
            },
            groups: self.inner.groups.iter().cloned().map(Into::into).collect(),
            next: self.next.clone(),
        }
    }

    /// Revalidates the exact source capability before using this page as current evidence.
    /// # Errors
    /// Returns original-account closure or generation replacement.
    pub fn validate(&self) -> Result<(), FfiError> {
        self.source.validate()
    }
}
#[uniffi::export]
impl FfiOperations {
    /// Pins a known backend message. Backend pin and channel gates remain authoritative.
    /// # Errors
    /// Returns definite denial or unknown dispatch; post-ack pin fetch failure is only a warning.
    pub async fn pin_message(
        &self,
        channel_id: String,
        message_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .pin_message(parse_uuid(&channel_id)?, parse_uuid(&message_id)?)
                .await?,
            |value| FfiOperationValue::Pinned {
                value: value.into(),
            },
        ))
    }
    /// Unpins a known message, without marking it read or moving any timeline window.
    /// # Errors
    /// Returns definite denial or unknown dispatch; post-ack pin fetch failure is only a warning.
    pub async fn unpin_message(
        &self,
        channel_id: String,
        message_id: String,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(
            self.inner
                .unpin_message(parse_uuid(&channel_id)?, parse_uuid(&message_id)?)
                .await?,
            |()| FfiOperationValue::Empty,
        ))
    }
    /// Lists reaction users in backend `(created_at, id)` tuple `order` (ascending: the order
    /// people reacted), all emoji together, at most 100 reactions a page, grouped only after
    /// raw pagination. A continuation keeps the order its first page was asked in.
    /// Human reaction mutations use `OutgoingService::enqueue(OperationKind::Reaction)`.
    /// # Errors
    /// Rejects foreign/stale cursor identities (or another order), malformed boundaries or
    /// typed backend failure.
    pub async fn reaction_users(
        &self,
        channel_id: String,
        message_id: String,
        order: FfiHistoryOrder,
        cursor: Option<Arc<FfiReactorCursor>>,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        let channel = parse_uuid(&channel_id)?;
        let message = parse_uuid(&message_id)?;
        let order = order.into();
        let previous = cursor.as_ref().map(|cursor| cursor.inner.clone());
        let result = self
            .inner
            .reaction_users(
                channel,
                message,
                order,
                cursor.map(|cursor| cursor.inner.clone()),
            )
            .await?;
        let source = ReactorSource {
            session: self.session.clone(),
            generation: result.generation,
            channel,
            message,
            order,
        };
        Ok(self.read(result, |value| FfiOperationValue::Reactors {
            value: Arc::new(FfiReactorPage::new(value, source, previous)),
        }))
    }
}
