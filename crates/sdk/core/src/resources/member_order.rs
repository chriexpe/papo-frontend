//! Insert a targeted join in the roster's existing order without reordering server evidence.

use super::{ResourceSnapshot, UserRecord};
use crate::Uuid;

impl ResourceSnapshot {
    pub(super) fn insert_member(&mut self, id: Uuid) {
        if self.members.contains(id) {
            return;
        }
        if let Some(user) = self.users.get(id) {
            let position = self.insertion_position(MemberStamp::of(user));
            self.members.insert(position, id);
        }
    }

    fn insertion_position(&mut self, new: MemberStamp) -> usize {
        let end = self.members.len();
        if new == MemberStamp::Missing {
            return end;
        }
        let key = |id| {
            self.users
                .get(id)
                .map_or(MemberStamp::Missing, MemberStamp::of)
        };
        match self.members_chronological {
            Some(true) => self
                .members
                .order()
                .binary_search_by(|id| key(*id).cmp(&new))
                .unwrap_or_else(|pos| pos),
            Some(false) => self
                .members
                .iter()
                .position(|id| key(id) > new)
                .unwrap_or(end),
            None => {
                // An early match needs no proof about the unread suffix. A scan that reaches
                // the end can certify order for later joins at no extra traversal cost.
                let mut previous = None;
                let mut sorted = true;
                let position = self.members.iter().position(|id| {
                    let old = key(id);
                    sorted &= previous.is_none_or(|previous| previous <= old);
                    previous = Some(old);
                    old > new
                });
                if !sorted || position.is_none() {
                    self.members_chronological = Some(sorted);
                }
                position.unwrap_or(end)
            }
        }
    }
}

// Missing or unparseable dates follow all dated members. Ties use the canonical backend ID.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum MemberStamp {
    Dated(i64, Uuid),
    Missing,
}

impl MemberStamp {
    fn of(user: &UserRecord) -> Self {
        user.created_at
            .as_deref()
            .and_then(|value| crate::parse_message_timestamp_us(value).ok())
            .map_or(Self::Missing, |us| Self::Dated(us, user.id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Generation;
    use crate::resource_admission::{Admission, Diagnostics};
    use crate::resources::AdmittedMutation;
    use papo_api::wire::UserSummary;

    fn member(n: u128, date: &str) -> UserSummary {
        UserSummary {
            id: Some(Uuid::from_u128(n).to_string()),
            created_at: Some(date.to_owned()),
            roles: Some(Vec::new()),
            ..UserSummary::default()
        }
    }

    fn roster(rows: Vec<UserSummary>) -> ResourceSnapshot {
        let own = Uuid::from_u128(1);
        let log = Diagnostics::default();
        let admission = Admission::for_test(own, &log);
        AdmittedMutation {
            roster: Some(admission.roster(rows).unwrap()),
            ..AdmittedMutation::default()
        }
        .apply(&ResourceSnapshot::empty(Generation(1)), own)
        .unwrap()
    }

    fn observe(old: &ResourceSnapshot, n: u128, date: &str) -> ResourceSnapshot {
        let own = Uuid::from_u128(1);
        let log = Diagnostics::default();
        let admission = Admission::for_test(own, &log);
        let batch = admission
            .summaries(&[Uuid::from_u128(n)], vec![member(n, date)])
            .unwrap();
        AdmittedMutation {
            summaries: vec![batch],
            ..AdmittedMutation::default()
        }
        .apply(old, own)
        .unwrap()
    }

    fn ids(snapshot: &ResourceSnapshot) -> Vec<u128> {
        snapshot.members.iter().map(|id| id.as_u128()).collect()
    }

    const FIRST: &str = "2026-01-01T23:00:00.000000Z";
    const SECOND: &str = "2026-01-02T22:00:00Z";
    const LAST: &str = "2026-01-02T23:00:00Z";

    #[test]
    fn retains_first_greater_position_for_unsorted_or_malformed_cached_data() {
        let base = roster(vec![member(1, FIRST), member(8, "legacy"), member(3, LAST)]);
        let joined = observe(&base, 2, SECOND);
        assert_eq!(ids(&joined), [1, 2, 8, 3]);
        assert_eq!(ids(&observe(&joined, 4, LAST)), [1, 2, 4, 8, 3]);
        assert_eq!(ids(&observe(&joined, 5, "legacy")), [1, 2, 8, 3, 5]);
        assert_eq!(ids(&base), [1, 8, 3]);
    }

    #[test]
    fn authoritative_roster_order_replaces_a_previous_order_proof() {
        let old = observe(&roster(vec![member(1, FIRST)]), 3, LAST);
        assert_eq!(old.members_chronological, Some(true));
        let log = Diagnostics::default();
        let own = Uuid::from_u128(1);
        let admission = Admission::for_test(own, &log);
        let replacement = AdmittedMutation {
            roster: Some(
                admission
                    .roster(vec![member(3, LAST), member(1, FIRST)])
                    .unwrap(),
            ),
            ..AdmittedMutation::default()
        }
        .apply(&old, own)
        .unwrap();
        assert_eq!(ids(&observe(&replacement, 2, SECOND)), [2, 3, 1]);
    }

    #[test]
    fn a_changed_existing_timestamp_invalidates_the_sorted_fast_path() {
        let base = roster(vec![member(1, FIRST), member(4, LAST)]);
        let early = observe(&base, 2, SECOND);
        assert_eq!(
            early.members_chronological, None,
            "the unread suffix needs no proof"
        );
        let appended = observe(&base, 5, "2026-01-03T00:00:00Z");
        assert_eq!(appended.members_chronological, Some(true));
        let partial = observe(&appended, 8, "legacy");
        let joined = observe(&partial, 2, SECOND);
        let tie = observe(&joined, 3, "2026-01-02T19:00:00-03:00");
        assert_eq!(ids(&tie), [1, 2, 3, 4, 5, 8]);
        // The server's correction changes a key without moving the existing member.
        let corrected = observe(&tie, 1, LAST);
        assert_eq!(ids(&observe(&corrected, 6, SECOND)), [6, 1, 2, 3, 4, 5, 8]);
        assert_eq!(ids(&tie), [1, 2, 3, 4, 5, 8]);
    }
}
