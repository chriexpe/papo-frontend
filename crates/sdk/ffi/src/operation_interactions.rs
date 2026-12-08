//! Confirmed pins and exact opaque reactor pagination from the original account generation.

use std::sync::Arc;
use papo_sdk_ui::sdk as sdk;
use crate::{identity::parse_uuid, operation_result::*, operation_wire::FfiMessageReactionGroup, operations::FfiOperations};

#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiHistoryOrder { Ascending, Descending }
impl From<FfiHistoryOrder> for sdk::HistoryOrder {
    fn from(value: FfiHistoryOrder) -> Self { match value { FfiHistoryOrder::Ascending => Self::Asc, FfiHistoryOrder::Descending => Self::Desc } }
}
#[derive(uniffi::Object)]
pub struct FfiReactorCursor { inner: sdk::operations::interactions::ReactorCursor }
#[derive(Clone, uniffi::Record)]
pub struct FfiReactorPage { pub groups: Vec<FfiMessageReactionGroup>, pub next: Option<Arc<FfiReactorCursor>> }
impl From<sdk::operations::interactions::ReactorPage> for FfiReactorPage {
    fn from(value: sdk::operations::interactions::ReactorPage) -> Self {
        Self { groups: value.groups.into_iter().map(Into::into).collect(), next: value.next.map(|inner| Arc::new(FfiReactorCursor { inner })) }
    }
}
#[uniffi::export]
impl FfiOperations {
    /// Pins a known backend message. Backend pin and channel gates remain authoritative.
    /// # Errors
    /// Returns definite denial or unknown dispatch; post-ack pin fetch failure is only a warning.
    pub async fn pin_message(&self, channel_id: String, message_id: String) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(self.inner.pin_message(parse_uuid(&channel_id)?, parse_uuid(&message_id)?).await?, |value| FfiOperationValue::Pinned { value: value.into() }))
    }
    /// Unpins a known message, without marking it read or moving any timeline window.
    /// # Errors
    /// Returns definite denial or unknown dispatch; post-ack pin fetch failure is only a warning.
    pub async fn unpin_message(&self, channel_id: String, message_id: String) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.ack(self.inner.unpin_message(parse_uuid(&channel_id)?, parse_uuid(&message_id)?).await?, |_| FfiOperationValue::Empty))
    }
    /// Lists reaction users in backend `(created_at, id)` tuple `order` (ascending: the order
    /// people reacted), all emoji together, at most 100 reactions a page, grouped only after
    /// raw pagination. A continuation keeps the order its first page was asked in.
    /// Human reaction mutations use `OutgoingService::enqueue(OperationKind::Reaction)`.
    /// # Errors
    /// Rejects foreign/stale cursor identities (or another order), malformed boundaries or
    /// typed backend failure.
    pub async fn reaction_users(&self, channel_id: String, message_id: String, order: FfiHistoryOrder, cursor: Option<Arc<FfiReactorCursor>>) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.read(self.inner.reaction_users(parse_uuid(&channel_id)?, parse_uuid(&message_id)?, order.into(), cursor.map(|cursor| cursor.inner.clone())).await?, |value| FfiOperationValue::Reactors { value: value.into() }))
    }
}
