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
pub struct FfiCallViewSubscription {
    stream: PullStream<ui::CallView>,
}
#[uniffi::export]
impl FfiCallViewSubscription {
    pub async fn next(&self) -> Result<Option<FfiCallView>, FfiError> {
        let view: Option<ui::CallView> = self.stream.next().await?;
        Ok(view.map(FfiCallView::from))
    }
    pub fn cancel(&self) {
        self.stream.close();
    }
}
#[derive(uniffi::Object)]
pub struct FfiClientCallSubscription {
    stream: PullStream<Option<ui::ClientCall>>,
}
#[uniffi::export]
impl FfiClientCallSubscription {
    /// A None item is represented by FfiClientCallView::None; absent result means closed.
    pub async fn next(&self) -> Result<Option<FfiClientCallView>, FfiError> {
        let view: Option<Option<ui::ClientCall>> = self.stream.next().await?;
        Ok(view.map(FfiClientCallView::from))
    }
    pub fn cancel(&self) {
        self.stream.close();
    }
}
#[uniffi::export]
impl FfiSession {
    pub fn connect_voice(&self, channel_id: String) -> Result<FfiVoiceCapability, FfiError> {
        Ok(ui::CallService::new(self.inner.clone())
            .connect_voice(parse_uuid(&channel_id)?)
            .into())
    }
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
    pub fn active_call(&self) -> Option<Arc<FfiCall>> {
        self.handle
            .active_call()
            .map(|(_, call)| FfiCall::from_sdk(call))
    }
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
