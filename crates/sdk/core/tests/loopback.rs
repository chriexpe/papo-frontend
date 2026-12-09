//! Proves SDK session policy over real loopback sockets; pure retry clocks stay in core unit tests.

#![cfg(feature = "test-support")]

#[path = "loopback/auth.rs"]
mod auth;
#[path = "loopback/cache.rs"]
mod cache;
#[path = "loopback/discovery.rs"]
mod discovery;
mod fixture;
#[path = "loopback/lifecycle.rs"]
mod lifecycle;
#[path = "loopback/member_refresh.rs"]
mod member_refresh;
#[path = "loopback/profiles.rs"]
mod profiles;
#[path = "loopback/provisioning.rs"]
mod provisioning;
#[path = "loopback/provisioning_outcomes.rs"]
mod provisioning_outcomes;
#[path = "loopback/provisioning_shutdown.rs"]
mod provisioning_shutdown;
#[path = "loopback/reconcile.rs"]
mod reconcile;
#[path = "loopback/removal.rs"]
mod removal;
#[path = "loopback/renewal.rs"]
mod renewal;
#[path = "loopback/renewal_failures.rs"]
mod renewal_failures;
#[path = "loopback/renewal_recovery.rs"]
mod renewal_recovery;
#[path = "loopback/renewal_refusals.rs"]
mod renewal_refusals;
