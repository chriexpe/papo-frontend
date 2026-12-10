//! Desktop's existing audit request and person matching, shared without native labels or clocks.

use papo_sdk::operations::audit::AuditRequest;
use papo_sdk::{HistoryOrder, Uuid};

/// Desktop avoids short accidental matches against a UUID prefix.
const ID_QUERY_MIN_BYTES: usize = 8;

/// Existing audit date choices; the native host supplies the current time and local midnight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AuditPeriod {
    /// No lower time bound.
    #[default]
    Any,
    /// Start of the host's current local day.
    Today,
    /// Seven elapsed days.
    Week,
    /// Thirty elapsed days.
    Month,
}

/// Builds the existing desktop audit query. Deleted means message deletion, not every deletion.
#[must_use]
pub fn administration_audit_request(
    deleted: bool,
    channel: Option<Uuid>,
    period: AuditPeriod,
    oldest_first: bool,
    now_us: i64,
    today_start_us: i64,
) -> AuditRequest {
    const DAY_US: i64 = 86_400 * 1_000_000;
    let since_us = match period {
        AuditPeriod::Any => None,
        AuditPeriod::Today => Some(today_start_us),
        AuditPeriod::Week => Some(now_us.saturating_sub(7 * DAY_US)),
        AuditPeriod::Month => Some(now_us.saturating_sub(30 * DAY_US)),
    };
    AuditRequest {
        action: deleted.then(|| "message.delete".to_owned()),
        since: since_us.and_then(|value| {
            chrono::DateTime::from_timestamp_micros(value).map(|at| at.to_rfc3339())
        }),
        order: oldest_first.then_some(HistoryOrder::Asc),
        channel,
        ..AuditRequest::default()
    }
}

/// Desktop's case and Latin-accent folding for settings and people search.
#[must_use]
pub fn administration_search_fold(words: &str) -> String {
    words
        .chars()
        .flat_map(char::to_lowercase)
        .map(|character| match character {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            other => other,
        })
        .collect()
}

/// Desktop's people predicate over already folded labels and query. IDs need eight characters.
#[must_use]
pub fn administration_person_matches(
    id: Uuid,
    folded_name: &str,
    folded_username: &str,
    query: &str,
) -> bool {
    let handle = query.strip_prefix('@').unwrap_or(query);
    folded_name.contains(query)
        || (!handle.is_empty() && folded_username.contains(handle))
        || (query.len() >= ID_QUERY_MIN_BYTES && id.to_string().starts_with(query))
}

/// Existing desktop actor-or-target filter. Actor names come from the current exact member map;
/// the caller supplies the target's result from [`administration_person_matches`].
#[must_use]
pub fn administration_audit_involves(
    actor_username: Option<&str>,
    actor_folded_name: Option<&str>,
    target_matches: bool,
    query: &str,
) -> bool {
    if query.is_empty() {
        return true;
    }
    let handle = query.strip_prefix('@').unwrap_or(query);
    let actor = actor_username.is_some_and(|username| {
        (!handle.is_empty() && administration_search_fold(username).contains(handle))
            || actor_folded_name.is_some_and(|name| name.contains(query))
    });
    actor || target_matches
}

#[cfg(test)]
mod tests {
    use super::{
        AuditPeriod, administration_audit_involves, administration_audit_request,
        administration_person_matches,
    };
    use papo_sdk::{HistoryOrder, Uuid};

    #[test]
    fn native_local_midnight_and_elapsed_week_keep_desktop_query_semantics() {
        let week = administration_audit_request(
            true,
            None,
            AuditPeriod::Week,
            true,
            1_796_292_000_000_000,
            0,
        );
        assert_eq!(week.since.as_deref(), Some("2026-11-26T10:00:00+00:00"));
        assert_eq!(week.action.as_deref(), Some("message.delete"));
        assert_eq!(week.order, Some(HistoryOrder::Asc));
        assert_eq!(week.deletions, None);
        let today = administration_audit_request(
            false,
            None,
            AuditPeriod::Today,
            false,
            0,
            1_796_288_400_000_000,
        );
        assert_eq!(today.since.as_deref(), Some("2026-12-03T09:00:00+00:00"));
    }

    #[test]
    fn actor_username_and_target_identity_use_the_same_existing_people_match() {
        let id = Uuid::from_u128(0x1234_5678_0000_0000_0000_0000_0000_0001);
        assert!(!administration_person_matches(
            id, "person", "user", "1234567"
        ));
        assert!(administration_person_matches(
            id, "person", "user", "12345678"
        ));
        assert!(administration_audit_involves(
            Some("álice"),
            None,
            false,
            "@alice"
        ));
        assert!(administration_audit_involves(None, None, true, "person"));
        assert!(!administration_audit_involves(
            None,
            Some("person"),
            false,
            "person"
        ));
    }
}
