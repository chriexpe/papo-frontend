//! One account incarnation's credential gate, keyring serialization and rotation state.
//! Platform uncertainty and generation validation live in the client-wide secret boundary.

use super::renewal::Renewal;
use crate::{
    Generation,
    secret::{SecretError, SecretFailure, SecretKey, SecretStoreBoundary, SecretValue},
};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

pub(super) struct Jar {
    /// A jar imported at startup has to pass whoami before any caller can use it.
    pub(super) verified_at: Option<Generation>,
    pub(super) rest: papo_api::RestClient,
}

pub(crate) struct Credentials {
    key: SecretKey,
    root: CancellationToken,
    serial: Mutex<()>,
    /// A rotation and terminal deletion exclude admission from the shared cookie jar.
    pub(super) jar: std::sync::Arc<Mutex<Option<Jar>>>,
    pub(crate) renewal: Renewal,
}

impl Credentials {
    pub(crate) fn new(key: SecretKey, root: CancellationToken) -> Self {
        Self {
            key,
            root,
            serial: Mutex::default(),
            jar: std::sync::Arc::default(),
            renewal: Renewal::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn key(&self) -> SecretKey {
        self.key
    }

    async fn acquire_secret_slot(
        &self,
        cancel: &CancellationToken,
    ) -> Result<tokio::sync::MutexGuard<'_, ()>, SecretError> {
        tokio::select! {
            biased;
            () = self.root.cancelled() => Err(SecretError::Failure(SecretFailure::Canceled)),
            () = cancel.cancelled() => Err(SecretError::Failure(SecretFailure::Canceled)),
            guard = self.serial.lock() => Ok(guard),
        }
    }
    pub(super) async fn read_secret(
        &self,
        secrets: &SecretStoreBoundary,
        cancel: &CancellationToken,
    ) -> Result<Option<SecretValue>, SecretError> {
        let _guard = self.acquire_secret_slot(cancel).await?;
        secrets.read(self.key, cancel).await
    }
    pub(super) async fn write_secret(
        &self,
        secrets: &SecretStoreBoundary,
        value: SecretValue,
        cancel: &CancellationToken,
    ) -> Result<(), SecretError> {
        let _guard = self.acquire_secret_slot(cancel).await?;
        secrets.write(self.key, value, cancel).await
    }
    pub(super) async fn delete_secret(
        &self,
        secrets: &SecretStoreBoundary,
        cancel: &CancellationToken,
    ) -> Result<(), SecretError> {
        let _guard = self.acquire_secret_slot(cancel).await?;
        secrets.delete(self.key, cancel).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::test_store::{Behavior, Operation, ScriptedSecretStore};
    use crate::session::tests::session;
    use std::{sync::Arc, time::Duration};

    #[tokio::test(start_paused = true)]
    async fn session_secret_serialization_avoids_busy_races_across_readers_and_logout_delete() {
        let inner = session();
        let store = Arc::new(ScriptedSecretStore::default());
        let secrets = Arc::new(SecretStoreBoundary::new(
            store.clone(),
            Duration::from_secs(60),
        ));
        secrets
            .activate(inner.account, inner.credentials.key().generation())
            .unwrap();
        inner
            .credentials
            .write_secret(&secrets, SecretValue::new(b"token".to_vec()), &inner.root)
            .await
            .unwrap();
        store.push(Operation::Read, Behavior::Delay(Duration::from_secs(1)));
        let reader_inner = Arc::clone(&inner);
        let reader_secrets = Arc::clone(&secrets);
        let epoch = inner.epochs.current();
        let reader = tokio::spawn(async move {
            reader_inner
                .credentials
                .read_secret(&reader_secrets, &epoch.cancel)
                .await
        });
        tokio::task::yield_now().await;
        let deleter_inner = Arc::clone(&inner);
        let deleter_secrets = Arc::clone(&secrets);
        let deleter = tokio::spawn(async move {
            deleter_inner
                .credentials
                .delete_secret(&deleter_secrets, &deleter_inner.root)
                .await
        });
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(reader.await.unwrap().unwrap().is_some());
        deleter.await.unwrap().unwrap();
        assert!(store.snapshot(inner.credentials.key()).is_none());
    }
}
