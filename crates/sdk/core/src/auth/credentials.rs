//! One account incarnation's credential gate, keyring serialization and rotation state.
//! Platform uncertainty and generation validation live in the client-wide secret boundary.

use super::{renewal::Renewal, secret_record::SecretRecord};
use crate::{
    ClientError, Generation, PushDevice,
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
    ) -> Result<Option<SecretValue>, ClientError> {
        let _guard = self.acquire_secret_slot(cancel).await?;
        secrets
            .read(self.key, cancel)
            .await?
            .map(|value| SecretRecord::decode(&value).map(|record| record.credential()))
            .transpose()
    }
    pub(super) async fn write_secret(
        &self,
        secrets: &SecretStoreBoundary,
        value: SecretValue,
        cancel: &CancellationToken,
    ) -> Result<(), ClientError> {
        let _guard = self.acquire_secret_slot(cancel).await?;
        let mut record = match secrets.read(self.key, cancel).await? {
            Some(previous) => SecretRecord::decode(&previous)?,
            None => SecretRecord::from_credential(&value),
        };
        record.replace_credential(&value);
        Ok(secrets.write(self.key, record.encode()?, cancel).await?)
    }

    /// Serializes protected registration retention with every credential renewal.
    pub(crate) async fn retain_push(
        &self,
        secrets: &SecretStoreBoundary,
        device: Option<&PushDevice>,
        cancel: &CancellationToken,
    ) -> Result<(), ClientError> {
        let _guard = self.acquire_secret_slot(cancel).await?;
        let value = secrets
            .read(self.key, cancel)
            .await?
            .ok_or(ClientError::SignedOut)?;
        let mut record = SecretRecord::decode(&value)?;
        record.replace_push(device);
        Ok(secrets.write(self.key, record.encode()?, cancel).await?)
    }

    pub(crate) async fn retained_push(
        &self,
        secrets: &SecretStoreBoundary,
        cancel: &CancellationToken,
    ) -> Result<Option<PushDevice>, ClientError> {
        let _guard = self.acquire_secret_slot(cancel).await?;
        secrets
            .read(self.key, cancel)
            .await?
            .map(|value| SecretRecord::decode(&value).map(|record| record.push()))
            .transpose()
            .map(Option::flatten)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::test_store::{Behavior, Operation, ScriptedSecretStore};
    use crate::session::tests::session;
    use std::{sync::Arc, time::Duration};

    #[tokio::test(start_paused = true)]
    async fn session_secret_serialization_avoids_busy_races_between_reads_and_renewal_writes() {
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
                .write_secret(
                    &deleter_secrets,
                    SecretValue::new(b"renewed".to_vec()),
                    &deleter_inner.root,
                )
                .await
        });
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(reader.await.unwrap().unwrap().is_some());
        deleter.await.unwrap().unwrap();
        assert_eq!(
            inner
                .credentials
                .read_secret(&secrets, &inner.root)
                .await
                .unwrap()
                .unwrap()
                .expose(),
            b"renewed"
        );
    }
}
