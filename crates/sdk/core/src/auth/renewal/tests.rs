//! Which triggers rotate and when the cookie may be presented, at fixed wall times; the
//! rotation itself is proved over loopback.

use std::time::{Duration, SystemTime};

use papo_api::SessionExpiry;

use super::{Renewal, Standing, Trigger};

const HOUR: u64 = 60 * 60;

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

/// A session restored at 0 with a day-long token issued at 0.
fn restored() -> Renewal {
    let renewal = Renewal::default();
    renewal.restored(
        Some(SessionExpiry {
            expires_at: at(24 * HOUR),
            issued_at: Some(at(0)),
        }),
        false,
    );
    renewal
}

#[test]
fn a_token_is_presented_as_it_is_until_it_expires() {
    let renewal = restored();
    assert!(!renewal.must_renew(at(0)));
    assert!(!renewal.must_renew(at(20 * HOUR)));
    assert!(renewal.must_renew(at(24 * HOUR)));
    assert!(renewal.must_renew(at(72 * HOUR)));
}

#[test]
fn the_schedule_renews_in_the_last_quarter_of_the_lifetime() {
    let renewal = restored();
    assert_eq!(renewal.next_attempt(), Some(at(18 * HOUR)));
    assert!(!renewal.needed(Trigger::Due, at(18 * HOUR - 1)));
    assert!(renewal.needed(Trigger::Due, at(18 * HOUR)));
}

#[test]
fn a_token_of_unknown_age_is_renewed_before_use() {
    let renewal = Renewal::default();
    renewal.restored(None, false);
    assert!(renewal.must_renew(at(0)));
    assert!(renewal.needed(Trigger::Due, at(0)));
    assert_eq!(renewal.next_attempt(), Some(SystemTime::UNIX_EPOCH));
}

#[test]
fn a_rotation_left_in_flight_by_the_last_run_is_settled_first() {
    let renewal = Renewal::default();
    renewal.restored(
        Some(SessionExpiry {
            expires_at: at(24 * HOUR),
            issued_at: Some(at(0)),
        }),
        true,
    );
    assert!(renewal.must_renew(at(0)));
    assert!(renewal.needed(Trigger::Due, at(0)));
}

#[test]
fn refused_requests_share_the_rotation_that_followed_them() {
    let renewal = restored();
    let seen = renewal.rotations();
    assert!(renewal.needed(Trigger::Rejected { seen }, at(HOUR)));
    renewal.rotated(super::Deadline::assumed(at(HOUR)), at(HOUR));
    assert!(!renewal.needed(Trigger::Rejected { seen }, at(HOUR)));
    assert!(renewal.needed(
        Trigger::Rejected {
            seen: renewal.rotations()
        },
        at(HOUR)
    ));
}

#[test]
fn a_rotation_moves_the_deadline_and_spaces_the_next_one() {
    let renewal = restored();
    renewal.rotated(super::Deadline::assumed(at(19 * HOUR)), at(19 * HOUR));
    assert_eq!(renewal.next_attempt(), Some(at(37 * HOUR)));
    assert!(!renewal.needed(Trigger::Due, at(20 * HOUR)));
    assert!(!renewal.must_renew(at(30 * HOUR)));
}

#[test]
fn a_clock_far_ahead_does_not_rotate_in_a_loop() {
    let renewal = restored();
    // The server's new token already looks expired to this clock.
    renewal.rotated(super::Deadline::assumed(at(0)), at(30 * HOUR));
    assert!(!renewal.must_renew(at(30 * HOUR + 60)));
    assert!(!renewal.needed(Trigger::Due, at(30 * HOUR + 60)));
    assert_eq!(renewal.next_attempt(), Some(at(30 * HOUR + 600)));
}

#[test]
fn an_unknown_or_unsaved_rotation_blocks_presenting_the_stored_cookie() {
    let renewal = restored();
    renewal.set_standing(Standing::Uncertain);
    assert!(renewal.must_renew(at(0)));
    assert_eq!(renewal.next_attempt(), Some(SystemTime::UNIX_EPOCH));
    let rest = papo_api::RestClient::new("https://papo.invalid").unwrap();
    renewal.set_standing(Standing::Unsaved(rest));
    assert!(renewal.must_renew(at(0)));
    assert!(renewal.unsaved().is_some());
}

#[test]
fn a_denied_renewal_waits_for_an_explicit_one() {
    let renewal = restored();
    renewal.set_standing(Standing::Denied(super::Refusal::Identity));
    assert!(matches!(
        renewal.refusal(),
        Some(crate::ClientError::Identity)
    ));
    assert!(!renewal.must_renew(at(72 * HOUR)));
    assert!(!renewal.needed(Trigger::Due, at(72 * HOUR)));
    assert!(!renewal.needed(Trigger::Rejected { seen: 0 }, at(72 * HOUR)));
    assert!(renewal.needed(Trigger::Explicit, at(72 * HOUR)));
    assert_eq!(renewal.next_attempt(), None);
}

#[test]
fn only_a_refused_cookie_is_a_rejection() {
    use crate::ClientError;
    use papo_api::Error;
    assert!(super::is_rejection(&ClientError::Api(Error::Http {
        status: 401
    })));
    for error in [
        ClientError::Api(Error::Http { status: 403 }),
        ClientError::Api(Error::Http { status: 503 }),
        ClientError::Api(Error::Transport),
        ClientError::Timeout,
    ] {
        assert!(!super::is_rejection(&error), "{error:?}");
    }
}
