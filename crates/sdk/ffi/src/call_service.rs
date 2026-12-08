//! Atomic shared call/room and cross-account projections, plus the SDK's switch operation.
use crate::{
    call_errors::FfiCallError,
    call_settings::FfiCallSettings,
    call_view::{FfiCallView, FfiClientCallView, FfiVoiceCapability},
    calls::FfiCall,
    client::FfiClient,
    error::FfiError,
    identity::{FfiAccountId, parse_uuid},
    session::FfiSession,
    subscription::PullStream,
};
use futures_util::{StreamExt, stream};
use papo_sdk_ui as ui;
use std::sync::Arc;

#[derive(uniffi::Object)]
/// Cancellable exact-session call and room projection with an atomic initial image.
pub struct FfiCallViewSubscription {
    stream: PullStream<ui::CallView>,
}
#[uniffi::export]
impl FfiCallViewSubscription {
    /// Return the initial projection and then changed shared call facts; an absent result means
    /// closed.
    ///
    /// # Errors
    /// Returns busy if another pull is pending; cancellation ends observation without leaving
    /// the call.
    pub async fn next(&self) -> Result<Option<FfiCallView>, FfiError> {
        let view: Option<ui::CallView> = self.stream.next().await?;
        Ok(view.map(FfiCallView::from))
    }
    /// End this observation and release its source immediately; the active call continues.
    pub fn cancel(&self) {
        self.stream.close();
    }
}
#[derive(uniffi::Object)]
/// Cancellable cross-account view of the client-owned call lease and its terminal reason.
pub struct FfiClientCallSubscription {
    stream: PullStream<Option<ui::ClientCall>>,
}
#[uniffi::export]
impl FfiClientCallSubscription {
    /// An idle client is represented by `FfiClientCallView::None`; absent result means closed.
    ///
    /// # Errors
    /// Returns busy if another pull is pending; cancellation ends observation without leaving
    /// the call.
    pub async fn next(&self) -> Result<Option<FfiClientCallView>, FfiError> {
        let view: Option<Option<ui::ClientCall>> = self.stream.next().await?;
        Ok(view.map(FfiClientCallView::from))
    }
    /// End this observation and release its source immediately; the active call continues.
    pub fn cancel(&self) {
        self.stream.close();
    }
}
#[uniffi::export]
impl FfiSession {
    /// Read the shared connection capability for one channel from this exact session.
    ///
    /// # Errors
    /// Returns invalid input for an unparseable channel UUID; missing permission facts remain
    /// an unknown capability.
    pub fn connect_voice(&self, channel_id: &str) -> Result<FfiVoiceCapability, FfiError> {
        Ok(ui::CallService::new(self.inner.clone())
            .connect_voice(parse_uuid(channel_id)?)
            .into())
    }
    /// Observe one atomic shared image of this session call, rooms and voice permissions.
    ///
    /// # Errors
    /// Returns closed when the exact session has been retired.
    pub fn subscribe_calls(&self) -> Result<Arc<FfiCallViewSubscription>, FfiError> {
        self.ensure_open()?;
        let sub = ui::CallService::new(self.inner.clone()).subscribe();
        Ok(Arc::new(FfiCallViewSubscription {
            stream: PullStream::new(
                stream::once(std::future::ready(sub.snapshot)).chain(sub.stream),
            ),
        }))
    }
}
#[uniffi::export]
impl FfiClient {
    /// Leaves and drains the current SDK lease before joining another account's room.
    ///
    /// # Errors
    /// Preserves SDK account, room, settings and media-lease refusals; invalid foreign
    /// identities return invalid input.
    pub async fn switch_call(
        &self,
        account: FfiAccountId,
        channel_id: String,
        settings: FfiCallSettings,
    ) -> Result<Arc<FfiCall>, FfiCallError> {
        self.handle
            .switch_call(
                account.try_into().map_err(|_| FfiCallError::InvalidInput)?,
                parse_uuid(&channel_id).map_err(|_| FfiCallError::InvalidInput)?,
                settings
                    .try_into()
                    .map_err(|_| FfiCallError::InvalidInput)?,
            )
            .await
            .map(FfiCall::from_sdk)
            .map_err(Into::into)
    }
    /// Return a handle to the existing client call lease, when any, without starting another
    /// attempt.
    #[must_use]
    pub fn active_call(&self) -> Option<Arc<FfiCall>> {
        self.handle
            .active_call()
            .map(|(_, call)| FfiCall::from_sdk(call))
    }
    /// Observe the shared cross-account call lease, including its last terminal result.
    ///
    /// # Errors
    /// Returns closed after client shutdown.
    pub fn subscribe_client_call(&self) -> Result<Arc<FfiClientCallSubscription>, FfiError> {
        if self.handle.is_closed() {
            return Err(FfiError::Closed);
        }
        let sub = ui::ClientCallService::new(self.handle.clone()).subscribe();
        Ok(Arc::new(FfiClientCallSubscription {
            stream: PullStream::new(
                stream::once(std::future::ready(sub.snapshot)).chain(sub.stream),
            ),
        }))
    }
}
