//! Audit queries retain raw SDK pagination; extensible metadata crosses as a typed immutable tree.

use crate::{
    identity::parse_uuid,
    operation_interactions::FfiHistoryOrder,
    operation_result::{FfiOperationError, FfiOperationResult, FfiOperationValue},
    operations::FfiOperations,
};
use papo_sdk_ui::sdk::operations::audit as sdk;
use std::sync::Arc;

/// Exact backend audit filters plus the SDK's explicitly local channel/deletion selection.
#[derive(Clone, uniffi::Record)]
pub struct FfiAuditRequest {
    /// Exact backend action code; absence leaves the backend action filter unrestricted.
    pub action: Option<String>,
    /// Backend actor UUID, distinct from the retained actor display name in result rows.
    pub actor: Option<String>,
    /// Exact backend entity-type filter.
    pub entity_type: Option<String>,
    /// Inclusive RFC 3339 lower time bound, preserved unchanged on every page in either order.
    pub since: Option<String>,
    /// Inclusive RFC 3339 upper time bound.
    pub until: Option<String>,
    /// Backend ordering; absence preserves its descending default.
    pub order: Option<FfiHistoryOrder>,
    /// Local exact channel UUID filter against metadata; absent metadata does not match.
    pub channel: Option<String>,
    /// Local `.delete` suffix filter: true selects deletions, false excludes them, none keeps both.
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
/// Original SDK continuation tied to the same query, account and connection generation.
/// It can continue an empty visible page because it retains the final raw backend row.
#[derive(uniffi::Object)]
pub struct FfiAuditCursor {
    inner: sdk::AuditCursor,
}
/// Backend audit record with optional wire evidence and the existing shared presentation facts.
#[derive(Clone, uniffi::Record)]
pub struct FfiAuditEntry {
    /// The existing shared SDK UI interpretation, so native clients do not parse action codes.
    pub event: crate::audit_events::FfiAuditEvent,
    /// Original backend entry identity, without a synthesized fallback.
    pub id: Option<String>,
    /// Username retained by the backend, which does not supply an actor UUID in this row.
    pub actor_username: Option<String>,
    /// Original backend action code, including codes the SDK does not yet interpret.
    pub action: Option<String>,
    /// Original entity-type value, if supplied.
    pub entity_type: Option<String>,
    /// Original target user identity, if supplied.
    pub target_user_id: Option<String>,
    /// Extensible metadata map; absence remains distinct from a present empty map.
    pub metadata: Option<Vec<FfiAuditField>>,
    /// Original backend timestamp string, retaining its supplied precision.
    pub created_at: Option<String>,
}
/// Visible matching rows and continuation computed before the SDK applies local filters.
#[derive(Clone, uniffi::Record)]
pub struct FfiAuditPage {
    /// Matching records in the backend's original order, without a second local sort.
    pub entries: Vec<FfiAuditEntry>,
    /// Exact raw-page continuation, which may exist even when all visible rows were filtered out.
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
    /// Exact backend metadata field name.
    pub name: String,
    /// Original immutable metadata value, including explicit null.
    pub value: Arc<FfiAuditValue>,
}
/// Immutable extensible metadata value; its typed view preserves arrays, objects and scalar kinds.
#[derive(uniffi::Object)]
pub struct FfiAuditValue {
    inner: serde_json::Value,
}
/// One level of audit metadata; child values remain typed immutable objects.
#[derive(Clone, uniffi::Enum)]
pub enum FfiAuditValueView {
    /// An explicit metadata null, distinct from an absent field.
    Null,
    /// A metadata boolean.
    Boolean {
        /// Original boolean value.
        value: bool,
    },
    /// An integer representable by the signed 64-bit domain.
    Signed {
        /// Exact signed integer value.
        value: i64,
    },
    /// A nonnegative integer beyond the signed domain but representable as unsigned 64-bit.
    Unsigned {
        /// Exact unsigned integer value.
        value: u64,
    },
    /// A finite floating-point number held by the SDK's JSON parser.
    Decimal {
        /// Parsed binary64 value; no integer sentinel is substituted for unsupported numbers.
        value: f64,
    },
    /// A metadata string, without parsing it as a second request protocol.
    Text {
        /// Original text value.
        value: String,
    },
    /// An ordered metadata array.
    Array {
        /// Child values in original array order.
        values: Vec<Arc<FfiAuditValue>>,
    },
    /// A metadata object with named child values.
    Object {
        /// Original field names and typed values in the SDK map's iteration order.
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
    /// Materializes one immutable metadata level without exposing JSON as a string transport.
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
