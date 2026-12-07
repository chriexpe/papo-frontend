//! When a session token should be renewed and when it can no longer be used, as pure
//! arithmetic on wall-clock times; reading the clock and renewing belong to `renewal`.
//!
//! The backend's token lives 24 hours (`exp = iat + 24 h`). Renewal starts a quarter of
//! the lifetime before `exp` (6 hours): early enough that a server or network outage of a
//! few hours still leaves room to renew, late enough not to rotate needlessly. Client
//! and server clocks may disagree, so a token is treated as unusable a little before its
//! `exp`, and a rejection the clocks did not predict is handled as a rejection.

use std::time::{Duration, SystemTime};

use papo_api::SessionExpiry;

/// The backend's token lifetime, assumed when a token does not say its own.
pub(crate) const ASSUMED_LIFETIME: Duration = Duration::from_hours(24);

/// How long before its `exp` a token counts as unusable: client/server clock skew plus a
/// request's time in flight.
const EXPIRY_MARGIN: Duration = Duration::from_mins(2);

/// The least time between two scheduled renewals. A clock far ahead of the server's
/// would otherwise find every new token already due and rotate in a loop.
pub(crate) const MIN_SPACING: Duration = Duration::from_mins(10);

/// One token's deadline and lifetime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Deadline {
    expires_at: SystemTime,
    lifetime: Duration,
}

impl Deadline {
    /// From the token's own claims; without a sane `iat`, the backend's lifetime is assumed.
    pub(crate) fn from_claims(expiry: SessionExpiry) -> Self {
        let lifetime = expiry
            .issued_at
            .and_then(|issued_at| expiry.expires_at.duration_since(issued_at).ok())
            .filter(|lifetime| !lifetime.is_zero())
            .unwrap_or(ASSUMED_LIFETIME);
        Self {
            expires_at: expiry.expires_at,
            lifetime,
        }
    }

    /// For a token whose deadline is unknown (an opaque or legacy token) that was issued
    /// at `issued_at`: as if it had the backend's lifetime.
    pub(crate) fn assumed(issued_at: SystemTime) -> Self {
        Self {
            expires_at: issued_at + ASSUMED_LIFETIME,
            lifetime: ASSUMED_LIFETIME,
        }
    }

    /// With `expires_at` from a refresh answer in place of the token's own.
    pub(crate) fn expiring_at(self, expires_at: SystemTime) -> Self {
        Self { expires_at, ..self }
    }

    /// When renewal should start: a quarter of the lifetime before `exp`.
    pub(crate) fn renew_at(self) -> SystemTime {
        self.expires_at
            .checked_sub(self.lifetime / 4)
            .unwrap_or(SystemTime::UNIX_EPOCH)
    }

    /// Whether at `now` the server may already refuse the token.
    pub(crate) fn expired(self, now: SystemTime) -> bool {
        now + EXPIRY_MARGIN >= self.expires_at
    }
}

/// When the next scheduled renewal is due: at the deadline's renewal time, but never
/// sooner than [`MIN_SPACING`] after the last rotation.
pub(crate) fn next_renewal(deadline: Deadline, last_rotation: Option<SystemTime>) -> SystemTime {
    let renew_at = deadline.renew_at();
    match last_rotation {
        Some(rotated_at) => renew_at.max(rotated_at + MIN_SPACING),
        None => renew_at,
    }
}

#[cfg(test)]
mod tests {
    //! Deadline arithmetic at fixed times; no clock.

    use super::*;

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    const DAY: u64 = 24 * 60 * 60;

    #[test]
    fn a_day_long_token_renews_six_hours_before_it_expires() {
        let deadline = Deadline::from_claims(SessionExpiry {
            expires_at: at(1_000 + DAY),
            issued_at: Some(at(1_000)),
        });
        assert_eq!(deadline.renew_at(), at(1_000 + DAY - 6 * 60 * 60));
    }

    #[test]
    fn the_renewal_lead_follows_the_tokens_own_lifetime() {
        let deadline = Deadline::from_claims(SessionExpiry {
            expires_at: at(1_400),
            issued_at: Some(at(1_000)),
        });
        assert_eq!(deadline.renew_at(), at(1_300));
    }

    #[test]
    fn without_a_sane_iat_the_backends_lifetime_is_assumed() {
        for issued_at in [None, Some(at(2 * DAY)), Some(at(3 * DAY))] {
            let deadline = Deadline::from_claims(SessionExpiry {
                expires_at: at(2 * DAY),
                issued_at,
            });
            assert_eq!(deadline.renew_at(), at(2 * DAY - 6 * 60 * 60));
        }
    }

    #[test]
    fn an_unknown_deadline_is_assumed_a_day_from_issue() {
        let deadline = Deadline::assumed(at(1_000));
        assert_eq!(deadline.renew_at(), at(1_000 + 18 * 60 * 60));
        assert!(!deadline.expired(at(1_000 + DAY - 121)));
        assert!(deadline.expired(at(1_000 + DAY - 120)));
    }

    #[test]
    fn a_token_counts_as_expired_two_minutes_early_and_stays_expired() {
        let deadline = Deadline::from_claims(SessionExpiry {
            expires_at: at(10_000),
            issued_at: Some(at(1_000)),
        });
        assert!(!deadline.expired(at(9_879)));
        assert!(deadline.expired(at(9_880)));
        assert!(deadline.expired(at(10_000 + 3 * DAY)));
    }

    #[test]
    fn a_refresh_answers_expiry_replaces_the_claims_but_keeps_the_lifetime() {
        let deadline = Deadline::from_claims(SessionExpiry {
            expires_at: at(1_400),
            issued_at: Some(at(1_000)),
        })
        .expiring_at(at(2_400));
        assert_eq!(deadline.renew_at(), at(2_300));
    }

    #[test]
    fn renewals_are_spaced_even_when_a_new_token_already_looks_due() {
        let deadline = Deadline::from_claims(SessionExpiry {
            expires_at: at(1_400),
            issued_at: Some(at(1_000)),
        });
        assert_eq!(next_renewal(deadline, None), at(1_300));
        assert_eq!(next_renewal(deadline, Some(at(600))), at(1_300));
        assert_eq!(next_renewal(deadline, Some(at(1_250))), at(1_850));
    }

    #[test]
    fn an_overdue_deadline_is_due_at_once() {
        let deadline = Deadline::from_claims(SessionExpiry {
            expires_at: at(1_400),
            issued_at: Some(at(1_000)),
        });
        assert!(next_renewal(deadline, None) < at(5_000));
    }
}
