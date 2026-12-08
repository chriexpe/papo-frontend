//! What Settings › Diagnostics shows and does (`docs/design.md` §8): an
//! account's connection and its heartbeat's round trip, the media cache's
//! size, clearing it, and reconnecting.
//!
//! Owns reading those from the SDK and the jobs that act on them; the
//! connection, the measurement and the cache stay in the SDK. The rows are
//! `settings`', the shell carries the answers (`shell/settings_diagnostics`).

use papo_sdk::{AccountId, ClientHandle, ConnectionState, ConnectionStatus, RoundTrip};

/// An account's connection, as Diagnostics names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Link {
    /// Opening a connection.
    Connecting,
    /// Connected; the latest heartbeat's round trip in milliseconds, none
    /// until the first is answered.
    Online { round_trip_ms: Option<u32> },
    /// Not connected: no socket, or waiting to try again.
    Offline,
}

impl Link {
    /// The link `status` and `round_trip` say: a round trip counts only
    /// when the connection it measured is the one that is up.
    pub(crate) fn of(status: ConnectionStatus, round_trip: Option<RoundTrip>) -> Link {
        match status.state {
            ConnectionState::Connecting => Link::Connecting,
            ConnectionState::Online => Link::Online {
                round_trip_ms: round_trip
                    .filter(|measured| measured.generation == status.generation)
                    .map(|measured| {
                        u32::try_from(measured.round_trip.as_millis()).unwrap_or(u32::MAX)
                    }),
            },
            _ => Link::Offline,
        }
    }
}

/// Profile allocations shown in Diagnostics, from a single physical usage report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StorageUsage {
    pub(crate) total: u64,
    pub(crate) ordinary: u64,
    pub(crate) outgoing: u64,
    pub(crate) media: u64,
    pub(crate) staging: u64,
    pub(crate) staging_budget: u64,
}

/// Measures both buckets together so clearing media never misreports staged attachments.
pub(crate) async fn storage_usage(client: ClientHandle) -> Option<StorageUsage> {
    match client.disk_usage().await {
        Ok(report) => Some(StorageUsage {
            total: report.allocated_bytes,
            ordinary: report.ordinary_bytes,
            outgoing: report.outgoing_bytes,
            media: report.media_bytes,
            staging: report.staging_bytes,
            staging_budget: report.staging_budget_bytes,
        }),
        Err(error) => {
            log::warn!("profile storage could not be measured: {error}");
            None
        }
    }
}

/// Clears every signed-in account's media from the cache (`clear_cache`
/// removes the files no account refers to any more), then measures it
/// again; true when every account's clear worked.
pub(crate) async fn clear_media(client: ClientHandle) -> (bool, Option<StorageUsage>) {
    let registry = std::sync::Arc::clone(&client.subscribe_registry().borrow());
    let mut cleared = true;
    for account in &registry.accounts {
        let Ok(session) = client.session(account.id) else {
            continue;
        };
        if let Err(error) = session.media().clear_cache().await {
            log::warn!("an account's media cache was not cleared: {error}");
            cleared = false;
        }
    }
    (cleared, storage_usage(client).await)
}

/// Starts a new connection for `account`.
pub(crate) fn reconnect(client: &ClientHandle, account: AccountId) {
    match client.reconnect_account(account) {
        Ok(()) => log::info!("Diagnostics: reconnecting an account"),
        Err(error) => log::info!("Diagnostics: an account did not reconnect: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use papo_sdk::{ConnectionState, ConnectionStatus, Generation, RoundTrip};

    use super::Link;

    fn status(generation: u64, state: ConnectionState) -> ConnectionStatus {
        ConnectionStatus {
            generation: Generation::for_test(generation),
            state,
        }
    }

    #[test]
    fn a_round_trip_counts_only_for_the_connection_that_is_up() {
        let measured = Some(RoundTrip {
            generation: Generation::for_test(2),
            round_trip: Duration::from_millis(42),
        });
        assert_eq!(
            Link::of(status(2, ConnectionState::Online), measured),
            Link::Online {
                round_trip_ms: Some(42)
            }
        );
        assert_eq!(
            Link::of(status(3, ConnectionState::Online), measured),
            Link::Online {
                round_trip_ms: None
            },
            "an older connection's"
        );
        assert_eq!(
            Link::of(status(2, ConnectionState::Connecting), measured),
            Link::Connecting
        );
        assert_eq!(
            Link::of(status(2, ConnectionState::Offline), None),
            Link::Offline
        );
    }
}
