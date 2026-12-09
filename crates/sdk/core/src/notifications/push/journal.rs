//! FULL-committed push admission and stale-write fences. No provider token enters these rows.

use super::record::{Answer, Attempt, Fence, Mutation, Phase, Registration};
use crate::{
    AccountId, Registry, ServerId, StorageError,
    secret::{CredentialGeneration, SecretKey},
};
use rusqlite::{OptionalExtension, params};
use std::sync::Arc;

const COLUMNS: &str = "id,user_id,credential_generation,token_fingerprint,phase,fence,attempt";

impl Registry {
    pub(crate) async fn push_records(
        &self,
        server: ServerId,
    ) -> Result<Vec<Registration>, StorageError> {
        let lease = Arc::clone(&self.lease);
        Ok(self
            .readers
            .query(self.path.clone(), move |tx| {
                let _lease = lease;
                tx.prepare(&format!(
                    "SELECT {COLUMNS} FROM push_registrations WHERE server_id=? ORDER BY id"
                ))?
                .query_map([server.as_bytes()], |row| decode(server, row))?
                .collect()
            })
            .await?)
    }

    /// The caller already fenced and retained the exact protected token. Visibility is checked
    /// in this commit so a late registration cannot pass permanent removal's durable hide.
    pub(crate) async fn prepare_push(
        &self,
        key: SecretKey,
        fingerprint: [u8; 32],
        initial: Phase,
    ) -> Result<Registration, StorageError> {
        self.writer.write(move |tx| {
            let account = key.account();
            crate::registry::visible_account(tx, account)?;
            let generation = i64::try_from(key.generation().get()).map_err(|_| StorageError::InvalidState)?;
            let current: i64 = tx.query_row(
                "SELECT credential_generation FROM accounts WHERE server_id=?1 AND user_id=?2",
                params![account.server().as_bytes(), account.user().as_bytes()], |row| row.get(0),
            )?;
            if current != generation { return Err(StorageError::NotFound); }
            tx.execute(
                "INSERT OR IGNORE INTO push_registrations(server_id,user_id,credential_generation,token_fingerprint,phase) VALUES(?1,?2,?3,?4,?5)",
                params![account.server().as_bytes(),account.user().as_bytes(),generation,fingerprint,initial as i64],
            )?;
            Ok(tx.query_row(
                &format!("SELECT {COLUMNS} FROM push_registrations WHERE server_id=?1 AND user_id=?2 AND credential_generation=?3 AND token_fingerprint=?4"),
                params![account.server().as_bytes(),account.user().as_bytes(),generation,fingerprint],
                |row| decode(account.server(),row),
            )?)
        }).await
    }

    /// Records dispatch before polling the request; on restart this marker is Unknown.
    pub(crate) async fn start_push_attempt(
        &self,
        mut registration: Registration,
        mutation: Mutation,
    ) -> Result<Attempt, StorageError> {
        self.writer.write(move |tx| {
            // A previous marker whose settlement failed is as uncertain as one recovered
            // at startup. This new attempt is not that marker's original completion.
            if matches!(registration.phase, Phase::Registering | Phase::Deleting) {
                registration.fence = if registration.phase == Phase::Registering
                    || registration.fence == Fence::Register { Fence::Register } else { Fence::Delete };
            }
            if mutation == Mutation::Register {
                crate::registry::visible_account(tx, registration.account())?;
            }
            let sequence = registration.attempt.checked_add(1).ok_or(StorageError::InvalidState)?;
            if tx.execute(
                "UPDATE push_registrations SET phase=?1,attempt=?2,fence=?3 WHERE id=?4 AND attempt=?5",
                params![mutation.phase() as i64,sequence,registration.fence as i64,registration.id,registration.attempt],
            )? != 1 { return Err(StorageError::InvalidState); }
            Ok(Attempt { registration, mutation, sequence })
        }).await
    }

    /// Only this original admitted attempt may settle its marker. A prior unresolved write's
    /// fence survives even a later acknowledged DELETE; a replay cannot prove quiescence.
    pub(crate) async fn finish_push_attempt(
        &self,
        attempt: Attempt,
        answer: Answer,
    ) -> Result<Registration, StorageError> {
        self.writer.write(move |tx| {
            let original = &attempt.registration;
            let mut fence = original.fence;
            let phase = if answer == Answer::Unknown {
                fence = if fence == Fence::Register {
                    Fence::Register
                } else { attempt.mutation.fence() };
                Phase::Unknown
            } else if fence != Fence::None {
                Phase::Unknown
            } else {
                match (attempt.mutation, answer) {
                    (Mutation::Register, Answer::Acknowledged) => Phase::Registered,
                    (Mutation::Delete, Answer::Acknowledged) => Phase::Deleted,
                    (Mutation::Register, _) if matches!(original.phase, Phase::Registered | Phase::Pending) => original.phase,
                    (Mutation::Register, _) => Phase::Retired,
                    (Mutation::Delete, _) => Phase::Pending,
                }
            };
            if tx.execute(
                "UPDATE push_registrations SET phase=?1,fence=?2 WHERE id=?3 AND attempt=?4 AND phase=?5",
                params![phase as i64,fence as i64,original.id,attempt.sequence,attempt.mutation.phase() as i64],
            )? != 1 { return Err(StorageError::InvalidState); }
            if phase == Phase::Registered {
                // The acknowledged upsert transferred this exact token. A different account's
                // old record cannot later be mistaken for the new backend owner.
                tx.execute(
                    "UPDATE push_registrations SET phase=6 WHERE server_id=?1 AND token_fingerprint=?2 AND id<>?3 AND fence=0",
                    params![original.account().server().as_bytes(),original.fingerprint,original.id],
                )?;
            }
            Ok(Registration { phase, fence, attempt: attempt.sequence, ..attempt.registration })
        }).await
    }

    pub(crate) async fn forget_push(&self, key: SecretKey) -> Result<(), StorageError> {
        self.writer.write(move |tx| {
            let account = key.account();
            let generation = i64::try_from(key.generation().get()).map_err(|_| StorageError::InvalidState)?;
            tx.execute(
                "UPDATE push_registrations SET fence=max(fence,CASE phase WHEN 1 THEN 2 ELSE 1 END) WHERE server_id=?1 AND user_id=?2 AND credential_generation=?3 AND phase IN (1,3)",
                params![account.server().as_bytes(),account.user().as_bytes(),generation],
            )?;
            tx.execute(
                "DELETE FROM push_registrations WHERE server_id=?1 AND user_id=?2 AND credential_generation=?3 AND fence=0",
                params![account.server().as_bytes(),account.user().as_bytes(),generation],
            )?;
            tx.execute(
                "UPDATE push_registrations SET phase=7 WHERE server_id=?1 AND user_id=?2 AND credential_generation=?3",
                params![account.server().as_bytes(),account.user().as_bytes(),generation],
            )?;
            Ok(())
        }).await
    }

    pub(crate) async fn removal_pending(&self, account: AccountId) -> Result<bool, StorageError> {
        Ok(self.removal_job_id(account).await?.is_some())
    }

    pub(crate) async fn removal_job_id(
        &self,
        account: AccountId,
    ) -> Result<Option<i64>, StorageError> {
        let lease = Arc::clone(&self.lease);
        Ok(self
            .readers
            .query(self.path.clone(), move |tx| {
                let _lease = lease;
                tx.query_row(
                    "SELECT id FROM removal_jobs WHERE server_id=?1 AND user_id=?2",
                    params![account.server().as_bytes(), account.user().as_bytes()],
                    |row| row.get(0),
                )
                .optional()
            })
            .await?)
    }
}

fn decode(server: ServerId, row: &rusqlite::Row<'_>) -> rusqlite::Result<Registration> {
    let user = papo_api::Uuid::from_slice(&row.get::<_, Vec<u8>>(1)?)
        .map_err(|_| rusqlite::Error::InvalidQuery)?;
    let generation =
        u64::try_from(row.get::<_, i64>(2)?).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let fingerprint = row
        .get::<_, Vec<u8>>(3)?
        .try_into()
        .map_err(|_| rusqlite::Error::InvalidQuery)?;
    Ok(Registration {
        id: row.get(0)?,
        key: SecretKey::new(
            AccountId::new(server, user),
            CredentialGeneration::new(generation),
        ),
        fingerprint,
        phase: row.get::<_, i64>(4)?.try_into()?,
        fence: row.get::<_, i64>(5)?.try_into()?,
        attempt: row.get(6)?,
    })
}
