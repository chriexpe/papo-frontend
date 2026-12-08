//! Coalescing transport and private-session readiness; Online never means all history work completed.

use crate::{client::FfiClient, error::FfiError, session::FfiSession, subscription::Watch};
use papo_sdk_ui::sdk;
use std::sync::Arc;

#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiConnectionState {
    Connecting,
    Online,
    Backoff { retry_after_ms: u64 },
    Offline,
    Unsupported,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiConnectionStatus {
    pub generation: u64,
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

#[derive(uniffi::Object)]
pub struct FfiConnectionSubscription {
    inner: Watch<sdk::ConnectionStatus>,
}

#[uniffi::export]
impl FfiConnectionSubscription {
    pub async fn next(&self) -> Result<Option<FfiConnectionStatus>, FfiError> {
        Ok(self.inner.next().await?.map(Into::into))
    }
    pub fn cancel(&self) {
        self.inner.close();
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiRoundTrip {
    pub generation: u64,
    pub round_trip_us: u64,
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiRoundTripState {
    Unmeasured,
    Measured { value: FfiRoundTrip },
}

#[derive(uniffi::Object)]
pub struct FfiRoundTripSubscription {
    inner: Watch<Option<sdk::RoundTrip>>,
}

#[uniffi::export]
impl FfiRoundTripSubscription {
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
    pub fn cancel(&self) {
        self.inner.close();
    }
}

#[uniffi::export]
impl FfiSession {
    pub fn observe_connection(&self) -> Arc<FfiConnectionSubscription> {
        Arc::new(FfiConnectionSubscription {
            inner: Watch::new(self.inner.subscribe_connection()),
        })
    }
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
}

#[uniffi::export]
impl FfiSessionChanges {
    pub async fn next(&self) -> Result<bool, FfiError> {
        Ok(self.inner.next().await?.is_some())
    }
    pub fn cancel(&self) {
        self.inner.close();
    }
}

#[uniffi::export]
impl FfiClient {
    pub fn observe_session_changes(&self) -> Arc<FfiSessionChanges> {
        Arc::new(FfiSessionChanges {
            inner: Watch::new(self.handle.subscribe_session_changes()),
        })
    }
}
