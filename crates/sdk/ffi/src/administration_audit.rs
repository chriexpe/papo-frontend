//! Translation of existing shared audit date and person selection; native presentation owns clocks.

use papo_sdk_ui as ui;

/// Existing shared date choices, with no foreign-local time conversion policy.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiAuditPeriod {
    /// Any time.
    Any,
    /// Today from supplied local midnight.
    Today,
    /// Seven days.
    Week,
    /// Thirty days.
    Month,
}

impl From<FfiAuditPeriod> for ui::AuditPeriod {
    fn from(value: FfiAuditPeriod) -> Self {
        match value {
            FfiAuditPeriod::Any => Self::Any,
            FfiAuditPeriod::Today => Self::Today,
            FfiAuditPeriod::Week => Self::Week,
            FfiAuditPeriod::Month => Self::Month,
        }
    }
}

/// Builds the existing shared audit request from the native clock's Unix microseconds.
/// # Errors
/// Refuses a malformed optional channel UUID before dispatch.
#[uniffi::export]
pub fn administration_audit_request(
    deleted: bool,
    channel: &Option<String>,
    period: FfiAuditPeriod,
    oldest_first: bool,
    now_us: i64,
    today_start_us: i64,
) -> Result<crate::operation_audit::FfiAuditRequest, crate::operation_result::FfiOperationError> {
    let request = ui::administration_audit_request(
        deleted,
        channel
            .as_deref()
            .map(crate::identity::parse_uuid)
            .transpose()?,
        period.into(),
        oldest_first,
        now_us,
        today_start_us,
    );
    Ok(crate::operation_audit::FfiAuditRequest {
        action: request.action,
        actor: request.actor.map(|id| id.to_string()),
        entity_type: request.entity_type,
        since: request.since,
        until: request.until,
        order: request.order.map(|value| match value {
            ui::sdk::HistoryOrder::Asc => crate::operation_interactions::FfiHistoryOrder::Ascending,
            ui::sdk::HistoryOrder::Desc => {
                crate::operation_interactions::FfiHistoryOrder::Descending
            }
        }),
        channel: request.channel.map(|id| id.to_string()),
        deletions: request.deletions,
    })
}

/// Existing settings/people folding, exposed for an exact member lookup index.
#[uniffi::export]
#[must_use]
pub fn administration_search_fold(text: &str) -> String {
    ui::administration_search_fold(text)
}

/// Matches already folded native labels using the existing shared person predicate.
/// # Errors
/// Refuses a malformed member UUID.
#[uniffi::export]
pub fn administration_person_matches(
    id: &str,
    name: &str,
    username: &str,
    query: &str,
) -> Result<bool, crate::operation_result::FfiOperationError> {
    Ok(ui::administration_person_matches(
        crate::identity::parse_uuid(id)?,
        name,
        username,
        query,
    ))
}

/// Existing actor-or-target audit selection. Inputs are prepared by the current member view.
#[uniffi::export]
#[must_use]
pub fn administration_audit_involves(
    actor_username: &Option<String>,
    actor_name: &Option<String>,
    target_matches: bool,
    query: &str,
) -> bool {
    ui::administration_audit_involves(
        actor_username.as_deref(),
        actor_name.as_deref(),
        target_matches,
        query,
    )
}
