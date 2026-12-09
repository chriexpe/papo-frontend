//! Encoding of the one protected account credential entry. Push recovery bytes stay in
//! the platform `SecretStore`; durable push/removal metadata contains only fingerprints.

use crate::{ClientError, PushDevice, secret::SecretValue};
use serde::{Deserialize, Serialize};

/// Distinguishes SDK envelopes from the API's existing opaque credential snapshots.
const PREFIX: &[u8] = b"papo-sdk-credential\0\x01";

/// Protected payload, deliberately without diagnostic formatting.
#[derive(Deserialize, Serialize)]
pub(crate) struct SecretRecord {
    /// API-owned opaque credential snapshot, interpreted only by the API transport.
    credential: Vec<u8>,
    /// Recovery capability retained before the corresponding registration may dispatch.
    push: Option<PushSecret>,
}

/// Exact provider registration captured before its first dispatch.
#[derive(Deserialize, Serialize)]
struct PushSecret {
    /// Exact provider token; never a registry or diagnostic field.
    token: String,
    /// Original host platform spelling.
    platform: String,
    /// Optional original host label.
    device_name: Option<String>,
    /// Original registration provider.
    provider: String,
    /// Original provider application identifier.
    app_id: String,
}

impl SecretRecord {
    pub(crate) fn decode(value: &SecretValue) -> Result<Self, ClientError> {
        let bytes = value.expose();
        if let Some(encoded) = bytes.strip_prefix(PREFIX) {
            serde_json::from_slice(encoded).map_err(|_| ClientError::InvalidAuth)
        } else {
            // Existing entries contain the API snapshot directly. No previous provider
            // registration is inferred from that format's lack of tracking evidence.
            Ok(Self {
                credential: bytes.to_vec(),
                push: None,
            })
        }
    }

    pub(crate) fn credential(&self) -> SecretValue {
        SecretValue::new(self.credential.clone())
    }

    pub(crate) fn replace_credential(&mut self, value: &SecretValue) {
        self.credential = value.expose().to_vec();
    }

    pub(crate) fn from_credential(value: &SecretValue) -> Self {
        Self {
            credential: value.expose().to_vec(),
            push: None,
        }
    }

    pub(crate) fn push(&self) -> Option<PushDevice> {
        self.push.as_ref().map(|value| PushDevice {
            token: value.token.clone(),
            platform: value.platform.clone(),
            device_name: value.device_name.clone(),
            provider: value.provider.clone(),
            app_id: value.app_id.clone(),
        })
    }

    pub(crate) fn replace_push(&mut self, device: Option<&PushDevice>) {
        self.push = device.map(|value| PushSecret {
            token: value.token.clone(),
            platform: value.platform.clone(),
            device_name: value.device_name.clone(),
            provider: value.provider.clone(),
            app_id: value.app_id.clone(),
        });
    }

    pub(crate) fn encode(&self) -> Result<SecretValue, ClientError> {
        let mut bytes = PREFIX.to_vec();
        serde_json::to_writer(&mut bytes, self).map_err(|_| ClientError::InvalidAuth)?;
        Ok(SecretValue::new(bytes))
    }
}
