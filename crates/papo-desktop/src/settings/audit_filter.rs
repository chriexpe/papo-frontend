//! Server settings › Audit log's filters (`docs/design.md` §8): the chips under the person
//! search (Deleted messages, Type, Channel, Date, Order) and what each sends.
//!
//! The backend reads the deleted-messages action, the date and the order; the SDK keeps the
//! channel; Type and the person are matched here when the page draws, so changing them reads
//! nothing again. Owns the filter and the request it makes; reading is
//! `shell/server_settings_audit.rs`', the chips' look `settings/audit_view.rs`'.

use papo_sdk::operations::audit::AuditRequest;
use papo_sdk::{HistoryOrder, Uuid};
use papo_sdk_ui::{AuditEvent, AuditFamily};

use crate::strings;

/// How far back the Date chip reaches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AuditPeriod {
    #[default]
    Any,
    Today,
    Week,
    Month,
}

impl AuditPeriod {
    pub(crate) const ALL: [AuditPeriod; 4] = [
        AuditPeriod::Any,
        AuditPeriod::Today,
        AuditPeriod::Week,
        AuditPeriod::Month,
    ];
}

/// One of the filter chips.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum AuditChip {
    Deleted,
    Type,
    Channel,
    Date,
    Order,
    Clear,
}

/// The Audit log's filters, the person search aside (it is the panel's list search).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct AuditFilter {
    /// Deleted messages only.
    pub(crate) deleted: bool,
    /// One family of actions.
    pub(crate) family: Option<AuditFamily>,
    /// What happened in one channel.
    pub(crate) channel: Option<Uuid>,
    pub(crate) period: AuditPeriod,
    pub(crate) oldest_first: bool,
}

/// Microseconds in a day, for Last 7 days and Last 30 days.
const DAY_US: i64 = 86_400 * 1_000_000;

impl AuditFilter {
    /// Whether any chip is set (Clear filters shows then).
    pub(crate) fn any(&self) -> bool {
        *self != AuditFilter::default()
    }

    /// Whether `chip` is away from its default (it is highlighted then).
    pub(crate) fn set(&self, chip: AuditChip) -> bool {
        match chip {
            AuditChip::Deleted => self.deleted,
            AuditChip::Type => self.family.is_some(),
            AuditChip::Channel => self.channel.is_some(),
            AuditChip::Date => self.period != AuditPeriod::Any,
            AuditChip::Order => self.oldest_first,
            AuditChip::Clear => false,
        }
    }

    /// The same filter with only what the backend and the SDK read: a change to the rest
    /// (Type) reads nothing again.
    pub(crate) fn read_part(self) -> AuditFilter {
        AuditFilter {
            family: None,
            ..self
        }
    }

    /// The request the backend and the SDK read for this filter, with `now_us` the current
    /// time and `today_start_us` the start of the local day (both Unix microseconds).
    pub(crate) fn request(&self, now_us: i64, today_start_us: i64) -> AuditRequest {
        let since_us = match self.period {
            AuditPeriod::Any => None,
            AuditPeriod::Today => Some(today_start_us),
            AuditPeriod::Week => Some(now_us - 7 * DAY_US),
            AuditPeriod::Month => Some(now_us - 30 * DAY_US),
        };
        AuditRequest {
            // The SDK's `deletions` takes every `.delete` (channels, roles, emoji): the chip is
            // about messages, so it names the action.
            action: self.deleted.then(|| "message.delete".to_owned()),
            since: since_us.and_then(rfc3339),
            order: self.oldest_first.then_some(HistoryOrder::Asc),
            channel: self.channel,
            ..AuditRequest::default()
        }
    }

    /// Whether `event` passes the Type chip.
    pub(crate) fn keeps(&self, event: &AuditEvent) -> bool {
        self.family
            .is_none_or(|family| event.family == Some(family))
    }
}

/// A family as the Type menu names it.
pub(crate) fn family_name(family: AuditFamily) -> &'static str {
    match family {
        AuditFamily::Messages => strings::server_audit_type_messages(),
        AuditFamily::Channels => strings::server_audit_type_channels(),
        AuditFamily::Roles => strings::server_audit_type_roles(),
        AuditFamily::Members => strings::server_audit_type_members(),
        AuditFamily::Server => strings::server_audit_type_server(),
    }
}

/// A period as the Date menu names it.
pub(crate) fn period_name(period: AuditPeriod) -> &'static str {
    match period {
        AuditPeriod::Any => strings::server_audit_date_any(),
        AuditPeriod::Today => strings::server_audit_date_today(),
        AuditPeriod::Week => strings::server_audit_date_week(),
        AuditPeriod::Month => strings::server_audit_date_month(),
    }
}

/// A Unix time in microseconds as RFC 3339, in UTC.
fn rfc3339(at_us: i64) -> Option<String> {
    chrono::DateTime::from_timestamp_micros(at_us).map(|at| at.to_rfc3339())
}

#[cfg(test)]
mod tests {
    use papo_sdk::HistoryOrder;

    use super::{AuditChip, AuditFilter, AuditPeriod};

    const NOW_US: i64 = 1_796_292_000_000_000;

    #[test]
    fn deleted_messages_name_the_action_and_the_date_reaches_back() {
        let filter = AuditFilter {
            deleted: true,
            period: AuditPeriod::Week,
            oldest_first: true,
            ..AuditFilter::default()
        };
        let request = filter.request(NOW_US, NOW_US - 3_600_000_000);
        assert_eq!(request.action.as_deref(), Some("message.delete"));
        assert_eq!(request.since.as_deref(), Some("2026-11-26T10:00:00+00:00"));
        assert_eq!(request.order, Some(HistoryOrder::Asc));
        assert!(request.deletions.is_none());
    }

    #[test]
    fn today_starts_at_the_local_day_and_type_reads_nothing_again() {
        let today = AuditFilter {
            period: AuditPeriod::Today,
            ..AuditFilter::default()
        };
        let request = today.request(NOW_US, NOW_US - 3_600_000_000);
        assert_eq!(request.since.as_deref(), Some("2026-12-03T09:00:00+00:00"));
        let typed = AuditFilter {
            family: Some(papo_sdk_ui::AuditFamily::Roles),
            ..AuditFilter::default()
        };
        assert!(typed.set(AuditChip::Type) && typed.any());
        assert_eq!(typed.read_part(), AuditFilter::default());
    }
}
