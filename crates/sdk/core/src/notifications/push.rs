//! Authenticated push token ownership transitions; Firebase transport/configuration and native permissions stay in clients.

use super::{NotificationError, NotificationService};
use crate::ClientError;
use papo_api::wire::PushDeviceRequest;
mod commands;
mod journal;
pub(crate) mod record;
#[cfg(test)]
mod tests;

/// Host-supplied token metadata. Intentionally has no Debug/Serialize implementation in the SDK.
#[derive(Clone)]
pub struct PushDevice {
    /// Provider token; retained only in the generation-qualified platform `SecretStore`, never SDK files or diagnostics.
    pub token: String,
    /// Actual backend platform string (android/ios).
    pub platform: String,
    /// Optional host-provided non-secret label.
    pub device_name: Option<String>,
    /// Backend-supported provider, normally fcm.
    pub provider: String,
    /// The app that produced `token` at its provider: on FCM, the Firebase project ID the app
    /// was built with. Registration requires an exact ID ([`papo_api::is_push_app_id`]: no
    /// surrounding whitespace); removal ignores it.
    pub app_id: String,
}
impl PushDevice {
    /// The `PUT` body; `app_id` is validated before any request.
    pub(crate) fn put_body(&self) -> Result<PushDeviceRequest, NotificationError> {
        if !papo_api::is_push_app_id(&self.app_id) {
            return Err(NotificationError::InvalidData);
        }
        let mut request = self.delete_body()?;
        request.app_id = Some(self.app_id.clone());
        request.platform = Some(self.platform.clone());
        request.device_name.clone_from(&self.device_name);
        request.provider = Some(self.provider.clone());
        Ok(request)
    }
    /// The `DELETE` body. The backend ignores `app_id` there, so cleanup after a restart needs
    /// only the token.
    pub(crate) fn delete_body(&self) -> Result<PushDeviceRequest, NotificationError> {
        if self.token.is_empty() || self.token.trim() != self.token || self.token.len() > 4096 {
            return Err(NotificationError::InvalidData);
        }
        Ok(PushDeviceRequest {
            token: self.token.clone(),
            ..PushDeviceRequest::default()
        })
    }

    fn normalized(mut self) -> Result<Self, NotificationError> {
        if self.token.trim() != self.token {
            return Err(NotificationError::InvalidData);
        }
        self.device_name = self.device_name.map(|name| name.trim().to_owned());
        if self.provider.is_empty() {
            self.provider = "fcm".into();
        }
        if self.token.is_empty()
            || self.token.len() > 1024
            || self
                .device_name
                .as_ref()
                .is_some_and(|name| name.len() > 32)
        {
            return Err(NotificationError::InvalidData);
        }
        self.put_body()?;
        Ok(self)
    }
}
/// Remote ownership outcome, never a claim of real FCM delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PushRegistration {
    /// Backend acknowledged the active registration.
    Registered,
    /// Backend acknowledged removal (or owner-scoped 404).
    Removed,
    /// A mutation may have committed remotely; host must resolve explicitly with current ownership.
    Unknown,
    /// The backend refused the registration (`push-app-unsupported`): it holds no credential
    /// for this `app_id`, or push is off. The new token was not registered; retrying cannot
    /// help until the server's configuration changes. A different token this client held for
    /// the server was already removed first (rotation), as for any definite refusal.
    AppUnsupported,
    /// A removal or unresolved registration still owns the recovery credential.
    CleanupPending,
    /// An older remote write can still affect this effective token. A different token is needed.
    TokenFenced,
}

/// Serializes the authoritative durable push owner. It contains no second registration map.
#[derive(Default)]
pub(crate) struct PushState {
    pub serial: tokio::sync::Mutex<()>,
}

impl NotificationService {
    /// Retains recovery material before dispatch, and serializes backend-global token ownership.
    /// # Errors
    /// Returns malformed metadata, closed ownership, credential/storage failures or definite rejection.
    /// An admitted write with no established answer returns Unknown and is never replayed automatically.
    pub async fn register_push(
        &self,
        device: PushDevice,
    ) -> Result<PushRegistration, NotificationError> {
        let device = device.normalized()?;
        let session = self.session.clone();
        self.session
            .client
            .dispatch(async move { Ok(commands::register(&session, device).await) })
            .await?
    }

    /// Explicitly removes this account's tracked registration. No tracked entry is Unknown,
    /// not evidence of absence at a backend used by an older untracked SDK profile.
    /// # Errors
    /// Returns closed/stale ownership, credential/storage failures or definite backend rejection.
    pub async fn unregister_push(&self) -> Result<PushRegistration, NotificationError> {
        let session = self.session.clone();
        self.session
            .client
            .dispatch(async move { Ok(commands::unregister(&session, None).await) })
            .await?
    }

    /// Explicit owner-scoped cleanup using an exact host token, including after restart.
    /// # Errors
    /// Returns malformed metadata, closed ownership, credential/storage or definite backend failure.
    /// A replay cannot remove an older unresolved write's token-reuse fence.
    pub async fn unregister_push_device(
        &self,
        device: PushDevice,
    ) -> Result<PushRegistration, NotificationError> {
        device.delete_body()?;
        let session = self.session.clone();
        self.session
            .client
            .dispatch(async move { Ok(commands::unregister(&session, Some(device)).await) })
            .await?
    }
}

pub(crate) use commands::delete;

pub(crate) fn answer(response: &Result<(), ClientError>, deletion: bool) -> record::Answer {
    use papo_api::{Error as Api, ProblemKind};
    if response.is_ok()
        || deletion
            && matches!(response,
        Err(ClientError::Api(Api::Problem { status: 404, problem })) if problem.kind() == ProblemKind::NotFound)
    {
        return record::Answer::Acknowledged;
    }
    match response {
        Err(ClientError::Api(Api::NotDispatched)) => record::Answer::NotDispatched,
        Err(ClientError::Api(
            Api::Problem {
                status: 400..=499, ..
            }
            | Api::Http { status: 400..=499 },
        )) if !matches!(
            response,
            Err(ClientError::Api(
                Api::Problem { status: 408, .. } | Api::Http { status: 408 }
            ))
        ) =>
        {
            record::Answer::Rejected
        }
        _ => record::Answer::Unknown,
    }
}
