//! Observed admitted server display metadata; registry identity and image bytes retain their owners.

use std::sync::Arc;

use papo_sdk_ui as ui;
use papo_sdk_ui::sdk;

use crate::{
    error::FfiError, identity::FfiAccountId, session::FfiSession, subscription::PullStream,
};

/// Shared admitted server facts, with no inline icon bytes or invented fallback values.
#[derive(Clone, uniffi::Record)]
pub struct FfiAdmittedServer {
    /// Backend server UUID; distinct from the SDK's canonical-address server identity.
    pub id: String,
    /// Backend display name, when present.
    pub name: Option<String>,
    /// Backend icon format; request image data through this account's `ServerIcon` media source.
    pub icon_format: Option<String>,
    /// Confirmed backend owner UUID, when supplied.
    pub owner_id: Option<String>,
    /// Confirmed owner username, when supplied.
    pub owner_username: Option<String>,
    /// Backend public-access setting, with absence preserved.
    pub public: Option<bool>,
    /// Exact backend creation timestamp.
    pub created_at: Option<String>,
    /// Backend channel count, without inferring it from a permission-filtered list.
    pub channel_count: Option<i64>,
    /// Backend member count, without initiating roster or profile loading.
    pub member_count: Option<i64>,
    /// Backend role count, when supplied.
    pub role_count: Option<i64>,
}

impl From<&sdk::ServerRecord> for FfiAdmittedServer {
    fn from(value: &sdk::ServerRecord) -> Self {
        Self {
            id: value.id.to_string(),
            name: value.name.clone(),
            icon_format: value.icon_format.clone(),
            owner_id: value.owner_id.map(|id| id.to_string()),
            owner_username: value.owner_username.clone(),
            public: value.public,
            created_at: value.created_at.clone(),
            channel_count: value.channel_count,
            member_count: value.member_count,
            role_count: value.role_count,
        }
    }
}

/// One immutable display image, scoped to its original account and admitted resource generation.
#[derive(Clone, uniffi::Record)]
pub struct FfiServerMetadata {
    /// Exact source account; never inferred from current navigation.
    pub account: FfiAccountId,
    /// Resource generation supplying these facts, including retained offline metadata.
    pub generation: u64,
    /// Absent before admission; current action affordances come from capability observations.
    pub server: Option<FfiAdmittedServer>,
}

impl From<&ui::ServerMetadataView> for FfiServerMetadata {
    fn from(value: &ui::ServerMetadataView) -> Self {
        Self {
            account: value.account.into(),
            generation: value.generation.get(),
            server: value.server.as_deref().map(Into::into),
        }
    }
}

/// Atomic initial metadata and coalesced server changes; no resource table is serialized.
#[derive(uniffi::Object)]
pub struct FfiServerMetadataSubscription {
    initial: FfiServerMetadata,
    stream: PullStream<ui::ServerMetadataView>,
}

#[uniffi::export]
impl FfiServerMetadataSubscription {
    /// Returns the original image captured with this subscription.
    #[must_use]
    pub fn snapshot(&self) -> FfiServerMetadata {
        self.initial.clone()
    }

    /// Awaits changed metadata or generation; cancellation and source closure end the stream.
    /// # Errors
    /// Returns Busy if another pull on this observer is still active.
    pub async fn next(&self) -> Result<Option<FfiServerMetadata>, FfiError> {
        Ok(self.stream.next().await?.as_ref().map(Into::into))
    }

    /// Drops this observer's original SDK receiver and wakes a pending pull.
    pub fn cancel(&self) {
        self.stream.close();
    }
}

#[uniffi::export]
impl FfiSession {
    /// Observes current admitted server facts without discovery requests or a parallel cache.
    /// # Errors
    /// Returns closure of this original account capability.
    pub fn observe_server_metadata(
        &self,
    ) -> Result<Arc<FfiServerMetadataSubscription>, FfiError> {
        self.ensure_open()?;
        let value = ui::ServerMetadataService::new(self.inner.clone()).subscribe();
        Ok(Arc::new(FfiServerMetadataSubscription {
            initial: (&value.snapshot).into(),
            stream: PullStream::new(value.stream),
        }))
    }
}
