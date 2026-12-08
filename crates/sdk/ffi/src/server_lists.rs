//! Registry list observations retain SDK ordering, atomic batches and reset semantics.
use crate::{
    client::FfiClient,
    error::FfiError,
    identity::parse_server,
    registry::{FfiRemovalJob, FfiSavedAccount, FfiSavedServer},
    subscription::PullStream,
};
use papo_sdk_ui as ui;
use std::sync::Arc;

/// Applies the shared selected-account fallback to the account list the native view has applied.
/// Using that image, rather than re-reading a newer registry version, keeps one rail batch coherent.
///
/// # Errors
/// Returns `FfiError::InvalidInput` for a malformed server or account identity.
#[uniffi::export]
pub fn shown_account(
    accounts: Vec<FfiSavedAccount>,
    server_id: &str,
) -> Result<Option<FfiSavedAccount>, FfiError> {
    let server = parse_server(server_id)?;
    let accounts = accounts
        .into_iter()
        .map(|account| {
            let id = papo_sdk_ui::sdk::AccountId::try_from(account.id.clone())?;
            Ok((account, id))
        })
        .collect::<Result<Vec<_>, FfiError>>()?;
    Ok(
        ui::shown_account_by(accounts, server, |(account, id)| (*id, account.active))
            .map(|(account, _)| account),
    )
}
crate::list_diff::define_list_diff!(FfiServerDiff, FfiSavedServer);
crate::list_diff::define_list_diff!(FfiAccountDiff, FfiSavedAccount);
crate::list_diff::define_list_diff!(FfiRemovalDiff, FfiRemovalJob);
/// One FULL-committed registry projection captured with its observer.
#[derive(Clone, uniffi::Record)]
pub struct FfiServerListSnapshot {
    /// SDK registry version for all three lists.
    pub version: u64,
    /// Visible saved servers in durable order.
    pub servers: Vec<FfiSavedServer>,
    /// Visible saved accounts in durable server/account order.
    pub accounts: Vec<FfiSavedAccount>,
    /// Hidden recoverable removal jobs and their typed failures.
    pub removals: Vec<FfiRemovalJob>,
}
/// Apply all three list changes atomically before exposing this registry version.
#[derive(Clone, uniffi::Record)]
pub struct FfiServerListUpdate {
    /// SDK registry version after the complete batch.
    pub version: u64,
    /// Ordered edits to visible saved servers.
    pub servers: Vec<FfiServerDiff>,
    /// Ordered edits to saved accounts and active flags.
    pub accounts: Vec<FfiAccountDiff>,
    /// Ordered edits to recoverable cleanup progress.
    pub removals: Vec<FfiRemovalDiff>,
}
/// Atomic registry baseline and ordered three-list changes.
#[derive(uniffi::Object)]
pub struct FfiServerListSubscription {
    initial: FfiServerListSnapshot,
    stream: PullStream<ui::ServerListUpdate>,
}
#[uniffi::export]
impl FfiServerListSubscription {
    /// Returns one coherent image of this shared projection.
    pub fn snapshot(&self) -> FfiServerListSnapshot {
        self.initial.clone()
    }
    /// Awaits the next shared publication; cancellation and source closure end this observer.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiServerListUpdate>, FfiError> {
        Ok(self.stream.next().await?.map(|value| FfiServerListUpdate {
            version: value.version,
            servers: value
                .servers
                .into_iter()
                .map(|diff| FfiServerDiff::map(diff, |item| (&item).into()))
                .collect(),
            accounts: value
                .accounts
                .into_iter()
                .map(|diff| FfiAccountDiff::map(diff, |item| (&item).into()))
                .collect(),
            removals: value
                .removals
                .into_iter()
                .map(|diff| FfiRemovalDiff::map(diff, |item| (&item).into()))
                .collect(),
        }))
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        self.stream.close();
    }
}
/// Atomic saved-account baseline for one explicit server.
#[derive(Clone, uniffi::Record)]
pub struct FfiAccountListSnapshot {
    /// SDK registry version of this account list.
    pub version: u64,
    /// Saved accounts in durable order, including active flags.
    pub accounts: Vec<FfiSavedAccount>,
}
/// One ordered saved-account change for the selected server.
#[derive(Clone, uniffi::Record)]
pub struct FfiAccountListUpdate {
    /// SDK registry version after this batch.
    pub version: u64,
    /// Sequential account edits; Reset replaces the complete list.
    pub diffs: Vec<FfiAccountDiff>,
}
/// Atomic account baseline and ordered changes for one server.
#[derive(uniffi::Object)]
pub struct FfiAccountListSubscription {
    initial: FfiAccountListSnapshot,
    stream: PullStream<ui::AccountListUpdate>,
}
#[uniffi::export]
impl FfiAccountListSubscription {
    /// Returns one coherent image of this shared projection.
    pub fn snapshot(&self) -> FfiAccountListSnapshot {
        self.initial.clone()
    }
    /// Awaits the next shared publication; cancellation and source closure end this observer.
    ///
    /// # Errors
    /// Returns `FfiError::Busy` when another caller is already awaiting this observer.
    pub async fn next(&self) -> Result<Option<FfiAccountListUpdate>, FfiError> {
        Ok(self.stream.next().await?.map(|value| FfiAccountListUpdate {
            version: value.version,
            diffs: value
                .diffs
                .into_iter()
                .map(|diff| FfiAccountDiff::map(diff, |item| (&item).into()))
                .collect(),
        }))
    }
    /// Cancels this observation or active query without clearing durable account state.
    pub fn cancel(&self) {
        self.stream.close();
    }
}
#[uniffi::export]
impl FfiClient {
    /// Captures the shared server/account/removal baseline and subsequent ordered changes.
    pub fn observe_servers(&self) -> Arc<FfiServerListSubscription> {
        let value = ui::ServerListService::new(self.handle.clone()).subscribe();
        Arc::new(FfiServerListSubscription {
            initial: FfiServerListSnapshot {
                version: value.version,
                servers: value.snapshot.servers.iter().map(Into::into).collect(),
                accounts: value.snapshot.accounts.iter().map(Into::into).collect(),
                removals: value.snapshot.removals.iter().map(Into::into).collect(),
            },
            stream: PullStream::new(value.stream),
        })
    }
    /// Captures the shared account list for one explicit server and subsequent ordered changes.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` if the saved-server identifier is malformed.
    pub fn observe_accounts(
        &self,
        server_id: &str,
    ) -> Result<Arc<FfiAccountListSubscription>, FfiError> {
        let value = ui::ServerListService::new(self.handle.clone())
            .subscribe_accounts(parse_server(server_id)?);
        Ok(Arc::new(FfiAccountListSubscription {
            initial: FfiAccountListSnapshot {
                version: value.version,
                accounts: value.snapshot.iter().map(Into::into).collect(),
            },
            stream: PullStream::new(value.stream),
        }))
    }
}
