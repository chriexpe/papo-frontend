//! Audit queries retain raw SDK pagination; extensible metadata crosses as a typed immutable tree.

use crate::{
    identity::parse_uuid, operation_interactions::FfiHistoryOrder, operation_result::*,
    operations::FfiOperations,
};
use papo_sdk_ui::sdk::operations::audit as sdk;
use std::sync::Arc;

#[derive(Clone, uniffi::Record)]
pub struct FfiAuditRequest {
    pub action: Option<String>,
    pub actor: Option<String>,
    pub entity_type: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
    pub order: Option<FfiHistoryOrder>,
    pub channel: Option<String>,
    pub deletions: Option<bool>,
}
impl TryFrom<FfiAuditRequest> for sdk::AuditRequest {
    type Error = FfiOperationError;
    fn try_from(value: FfiAuditRequest) -> Result<Self, Self::Error> {
        Ok(Self {
            action: value.action,
            actor: value.actor.as_deref().map(parse_uuid).transpose()?,
            entity_type: value.entity_type,
            since: value.since,
            until: value.until,
            order: value.order.map(Into::into),
            channel: value.channel.as_deref().map(parse_uuid).transpose()?,
            deletions: value.deletions,
        })
    }
}
#[derive(uniffi::Object)]
pub struct FfiAuditCursor {
    inner: sdk::AuditCursor,
}
#[derive(Clone, uniffi::Record)]
pub struct FfiAuditEntry {
    /// The existing shared SDK UI interpretation, so native clients do not parse action codes.
    pub event: crate::audit_events::FfiAuditEvent,
    pub id: Option<String>,
    pub actor_username: Option<String>,
    pub action: Option<String>,
    pub entity_type: Option<String>,
    pub target_user_id: Option<String>,
    pub metadata: Option<Vec<FfiAuditField>>,
    pub created_at: Option<String>,
}
#[derive(Clone, uniffi::Record)]
pub struct FfiAuditPage {
    pub entries: Vec<FfiAuditEntry>,
    pub next: Option<Arc<FfiAuditCursor>>,
}
impl From<sdk::AuditPage> for FfiAuditPage {
    fn from(value: sdk::AuditPage) -> Self {
        Self {
            entries: value.entries.into_iter().map(Into::into).collect(),
            next: value.next.map(|inner| Arc::new(FfiAuditCursor { inner })),
        }
    }
}
impl From<sdk::AuditLogEntry> for FfiAuditEntry {
    fn from(value: sdk::AuditLogEntry) -> Self {
        Self {
            event: papo_sdk_ui::AuditEvent::of(&value).into(),
            id: value.id,
            actor_username: value.actor_username,
            action: value.action,
            entity_type: value.entity_type,
            target_user_id: value.target_user_id,
            created_at: value.created_at,
            metadata: value.metadata.map(|fields| {
                fields
                    .into_iter()
                    .map(|(name, value)| FfiAuditField {
                        name,
                        value: FfiAuditValue::new(value),
                    })
                    .collect()
            }),
        }
    }
}
/// Audit metadata is extensible backend data, not an alternative request or state protocol.
#[derive(Clone, uniffi::Record)]
pub struct FfiAuditField {
    pub name: String,
    pub value: Arc<FfiAuditValue>,
}
#[derive(uniffi::Object)]
pub struct FfiAuditValue {
    inner: serde_json::Value,
}
#[derive(Clone, uniffi::Enum)]
pub enum FfiAuditValueView {
    Null,
    Boolean {
        value: bool,
    },
    Signed {
        value: i64,
    },
    Unsigned {
        value: u64,
    },
    Decimal {
        value: f64,
    },
    Text {
        value: String,
    },
    Array {
        values: Vec<Arc<FfiAuditValue>>,
    },
    Object {
        fields: Vec<FfiAuditField>,
    },
    /// A numeric representation outside the binding's exact integer or finite float domain.
    UnsupportedNumber,
}
impl FfiAuditValue {
    fn new(inner: serde_json::Value) -> Arc<Self> {
        Arc::new(Self { inner })
    }
}
#[uniffi::export]
impl FfiAuditValue {
    pub fn view(&self) -> FfiAuditValueView {
        match &self.inner {
            serde_json::Value::Null => FfiAuditValueView::Null,
            serde_json::Value::Bool(value) => FfiAuditValueView::Boolean { value: *value },
            serde_json::Value::Number(value) => {
                if let Some(value) = value.as_i64() {
                    FfiAuditValueView::Signed { value }
                } else if let Some(value) = value.as_u64() {
                    FfiAuditValueView::Unsigned { value }
                } else if let Some(value) = value.as_f64().filter(|value| value.is_finite()) {
                    FfiAuditValueView::Decimal { value }
                } else {
                    FfiAuditValueView::UnsupportedNumber
                }
            }
            serde_json::Value::String(value) => FfiAuditValueView::Text {
                value: value.clone(),
            },
            serde_json::Value::Array(values) => FfiAuditValueView::Array {
                values: values.iter().cloned().map(Self::new).collect(),
            },
            serde_json::Value::Object(fields) => FfiAuditValueView::Object {
                fields: fields
                    .iter()
                    .map(|(name, value)| FfiAuditField {
                        name: name.clone(),
                        value: Self::new(value.clone()),
                    })
                    .collect(),
            },
        }
    }
}
#[uniffi::export]
impl FfiOperations {
    /// Reads one raw page (at most 100 rows), then applies local-only filters.
    /// `since` remains an inclusive lower date bound, not the last row's time:
    /// the backend resolves `last_id` to the exact cursor tuple in its ledger.
    /// # Errors
    /// Returns malformed filters/pages, stale cursors, backend denial or session errors.
    pub async fn audit_logs(
        &self,
        request: FfiAuditRequest,
        cursor: Option<Arc<FfiAuditCursor>>,
    ) -> Result<FfiOperationResult, FfiOperationError> {
        Ok(self.read(
            self.inner
                .audit_logs(request.try_into()?, cursor.map(|value| value.inner.clone()))
                .await?,
            |value| FfiOperationValue::Audit {
                value: value.into(),
            },
        ))
    }
}
