//! Multi-account inbox consumers delegate to SDK UI; account failure never invents another owner.

use crate::{
    client::FfiClient,
    identity::FfiAccountId,
    notification_error::FfiNotificationError,
    notification_records::{
        FfiInboxCursor, FfiInboxPage, FfiNotificationRecord, FfiNotificationTarget,
    },
    session::FfiSession,
};
use papo_sdk_ui as ui;
use std::sync::Arc;

/// One account's independent global-inbox result.
#[derive(Clone, uniffi::Enum)]
pub enum FfiAccountInbox {
    /// Authoritative page for the stated account.
    Ready {
        /// Source account.
        account: FfiAccountId,
        /// Original rows and cursor.
        page: FfiInboxPage,
    },
    /// This account can be retried without erasing other accounts' pages.
    Retry {
        /// Account whose fetch failed.
        account: FfiAccountId,
    },
    /// A future shared result which is not interpreted as success.
    Unsupported,
}

#[uniffi::export]
impl FfiClient {
    /// Fetches one account independently. Use this for incremental global-inbox presentation.
    ///
    /// # Errors
    /// Returns invalid identity, a missing/revoked account, malformed page or backend failure.
    pub async fn notification_inbox(
        &self,
        account: FfiAccountId,
        cursor: Option<FfiInboxCursor>,
    ) -> Result<FfiInboxPage, FfiNotificationError> {
        let account = account
            .try_into()
            .map_err(|_| FfiNotificationError::InvalidData)?;
        Ok(ui::NotificationClient::new(self.handle.clone())
            .inbox(account, cursor.map(Into::into))
            .await?
            .into())
    }

    /// Explicit aggregate query, not a startup/readiness gate. SDK UI bounds concurrent requests.
    pub async fn notification_inboxes(&self) -> Vec<FfiAccountInbox> {
        ui::NotificationClient::new(self.handle.clone())
            .inboxes()
            .await
            .into_iter()
            .map(|result| match result {
                ui::AccountInbox::Ready { account, page } => FfiAccountInbox::Ready {
                    account: account.into(),
                    page: page.as_ref().clone().into(),
                },
                ui::AccountInbox::Retry(account) => FfiAccountInbox::Retry {
                    account: account.into(),
                },
                _ => FfiAccountInbox::Unsupported,
            })
            .collect()
    }

    /// Resolves an original held inbox row using the shared account/generation validation.
    ///
    /// # Errors
    /// Rejects an account replacement, stale generation or missing/inaccessible channel.
    pub fn notification_target(
        &self,
        record: &Arc<FfiNotificationRecord>,
    ) -> Result<Arc<FfiNotificationTarget>, FfiNotificationError> {
        let item = ui::NotificationItem {
            record: record.inner.clone(),
        };
        Ok(Arc::new(FfiNotificationTarget {
            inner: ui::NotificationClient::new(self.handle.clone()).target(&item)?,
        }))
    }

    /// Resolves a push account hint only when explicit or unique. The payload is never display authority.
    ///
    /// # Errors
    /// Returns invalid identity, an ambiguous implicit account, or an unavailable/revoked account.
    pub fn notification_push_account(
        &self,
        account: Option<FfiAccountId>,
    ) -> Result<Arc<FfiSession>, FfiNotificationError> {
        let account = account
            .map(TryInto::try_into)
            .transpose()
            .map_err(|_| FfiNotificationError::InvalidData)?;
        Ok(FfiSession::from_sdk(
            ui::NotificationClient::new(self.handle.clone()).push_account(account)?,
        ))
    }
}
