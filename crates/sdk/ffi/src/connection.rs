//! Coalescing transport and private-session readiness; Online never means all history work completed.

use crate::{client::FfiClient, error::FfiError, session::FfiSession, subscription::Watch};
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// Transport state only; authentication and cache reconciliation have independent owners.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiConnectionState {
    /// The SDK is establishing one gateway socket.
    Connecting,
    /// The socket is established; this makes no promise about history freshness.
    Online,
    /// The SDK owns a scheduled retry and will not start it before its monotonic deadline.
    Backoff {
        /// Remaining milliseconds when this value was marshalled, saturating at zero.
        retry_after_ms: u64,
    },
    /// No gateway socket or retry is active.
    Offline,
    /// A future transport state that this binding does not treat as online.
    Unsupported,
}

/// A coalescing observation stamped with the connection generation that produced it.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiConnectionStatus {
    /// Socket epoch; it is not an account credential generation or a call attempt.
    pub generation: u64,
    /// Current transport state for that epoch.
    pub state: FfiConnectionState,
}

impl From<sdk::ConnectionStatus> for FfiConnectionStatus {
    fn from(value: sdk::ConnectionStatus) -> Self {
        Self {
            generation: value.generation.get(),
            state: match value.state {
                sdk::ConnectionState::Connecting => FfiConnectionState::Connecting,
                sdk::ConnectionState::Online => FfiConnectionState::Online,
                sdk::ConnectionState::Backoff { retry_at } => FfiConnectionState::Backoff {
                    retry_after_ms: u64::try_from(
                        retry_at
                            .saturating_duration_since(tokio::time::Instant::now())
                            .as_millis(),
                    )
                    .unwrap_or(u64::MAX),
                },
                sdk::ConnectionState::Offline => FfiConnectionState::Offline,
                _ => FfiConnectionState::Unsupported,
            },
        }
    }
}

/// Latest-value connection watch bound to the original session; intermediate changes may coalesce.
#[derive(uniffi::Object)]
pub struct FfiConnectionSubscription {
    inner: Watch<sdk::ConnectionStatus>,
}

#[uniffi::export]
impl FfiConnectionSubscription {
    /// Returns the initial/current value, then subsequent changes; `None` means this watch closed.
    ///
    /// # Errors
    /// Returns `Busy` when another pull on this subscription is still pending.
    pub async fn next(&self) -> Result<Option<FfiConnectionStatus>, FfiError> {
        Ok(self.inner.next().await?.map(Into::into))
    }
    /// Ends this watch and wakes its parked pull without stopping the session's transport.
    pub fn cancel(&self) {
        self.inner.close();
    }
}

/// Measured gateway heartbeat latency from one connection generation.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiRoundTrip {
    /// Socket epoch that sent and acknowledged this heartbeat.
    pub generation: u64,
    /// Time from heartbeat send to acknowledgement, in microseconds.
    pub round_trip_us: u64,
}

/// Separates a missing measurement from both zero latency and subscription closure.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiRoundTripState {
    /// The SDK has no current heartbeat measurement.
    Unmeasured,
    /// A heartbeat acknowledgement supplied a latency measurement.
    Measured {
        /// Generation-stamped duration measured by the SDK.
        value: FfiRoundTrip,
    },
}

/// Coalescing heartbeat-latency watch on the original session.
#[derive(uniffi::Object)]
pub struct FfiRoundTripSubscription {
    inner: Watch<Option<sdk::RoundTrip>>,
}

#[uniffi::export]
impl FfiRoundTripSubscription {
    /// Returns the latest latency state, or `None` once this watch closes.
    ///
    /// # Errors
    /// Returns `Busy` when another pull on this subscription is still pending.
    pub async fn next(&self) -> Result<Option<FfiRoundTripState>, FfiError> {
        Ok(self.inner.next().await?.map(|value| {
            value.map_or(FfiRoundTripState::Unmeasured, |value| {
                FfiRoundTripState::Measured {
                    value: FfiRoundTrip {
                        generation: value.generation.get(),
                        round_trip_us: u64::try_from(value.round_trip.as_micros())
                            .unwrap_or(u64::MAX),
                    },
                }
            })
        }))
    }
    /// Releases this latency observer and wakes any pending pull.
    pub fn cancel(&self) {
        self.inner.close();
    }
}

#[uniffi::export]
impl FfiSession {
    /// Opens a latest-value connection observer without creating a socket or reconnect owner.
    #[must_use]
    pub fn observe_connection(&self) -> Arc<FfiConnectionSubscription> {
        Arc::new(FfiConnectionSubscription {
            inner: Watch::new(self.inner.subscribe_connection()),
        })
    }
    /// Opens a latest-value latency observer; unmeasured state is delivered explicitly.
    #[must_use]
    pub fn observe_round_trip(&self) -> Arc<FfiRoundTripSubscription> {
        Arc::new(FfiRoundTripSubscription {
            inner: Watch::new(self.inner.subscribe_round_trip()),
        })
    }
}

/// A bounded wakeup only. Resolve a fresh exact account explicitly after each `true`.
#[derive(uniffi::Object)]
pub struct FfiSessionChanges {
    inner: Watch<()>,
    /// The client whose session map this watches; its shutdown ends the observation.
    client: sdk::ClientHandle,
}

#[uniffi::export]
impl FfiSessionChanges {
    /// Waits for a coalesced session-map wakeup; `false` means the watch closed or the client
    /// shut down. The SDK's session map wakes once at shutdown and never closes its watch.
    ///
    /// # Errors
    /// Returns `Busy` when another pull on this subscription is still pending.
    pub async fn next(&self) -> Result<bool, FfiError> {
        if self.client.is_closed() {
            return Ok(false);
        }
        let woke = self.inner.next().await?.is_some();
        Ok(woke && !self.client.is_closed())
    }
    /// Stops this wakeup observer without removing any account or session.
    pub fn cancel(&self) {
        self.inner.close();
    }
}

#[uniffi::export]
impl FfiClient {
    /// Observes session-map changes; resolve each desired account again after a wakeup.
    pub fn observe_session_changes(&self) -> Arc<FfiSessionChanges> {
        Arc::new(FfiSessionChanges {
            inner: Watch::new(self.handle.subscribe_session_changes()),
            client: self.handle.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    //! Session-change observation across client shutdown, against a loopback backend.

    use crate::test_support::{Harness, TestResult};
    use papo_sdk_ui::sdk;

    #[test]
    fn session_changes_end_when_the_client_shuts_down() -> TestResult {
        let h = Harness::open(sdk::ClientConfig::default())?;
        let changes = h.client.observe_session_changes();
        h.client.shutdown()?;
        // The shutdown wakeup ends the observation instead of leaving a pull waiting forever.
        assert!(!h.run(changes.next())??);
        assert!(!h.run(changes.next())??);
        Ok(())
    }
}
