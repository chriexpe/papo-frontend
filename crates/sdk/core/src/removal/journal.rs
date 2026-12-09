//! Removal journal persistence; external cleanup is executed by the step runner.

use super::{
    PushCleanupFailure, PushCleanupStatus, RemovalFailureKind, RemovalJob, RemovalJobs,
    RemovalMode, RemovalStep, RemovalTarget,
};
use crate::secret::{CredentialGeneration, SecretKey};
use crate::{AccountId, ServerAddress, StorageError};
use rusqlite::{OptionalExtension, params};

impl RemovalJobs {
    /// Returns unfinished jobs and their last persistent failure, in recovery order.
    ///
    /// # Errors
    /// Returns a read failure or malformed journal data.
    pub async fn pending(&self) -> Result<Vec<RemovalJob>, StorageError> {
        let lease = std::sync::Arc::clone(&self.registry.lease);
        Ok(self.registry.readers.query(self.registry.path.clone(), move |tx| {
            let _lease=lease;
            tx.prepare("SELECT j.id,s.canonical_address,j.user_id,j.step,j.failure,a.credential_generation,s.id,j.mode,j.push_state,j.push_failure,j.push_status,j.logout_done FROM removal_jobs j JOIN servers s ON s.id=j.server_id LEFT JOIN accounts a ON a.server_id=j.server_id AND a.user_id=j.user_id ORDER BY j.user_id IS NULL,j.id")?
                .query_map([], |row| {
                    let address = ServerAddress::parse(&row.get::<_,String>(1)?).map_err(|_|rusqlite::Error::InvalidQuery)?;
                    let server = address.id();
                    if row.get::<_,Vec<u8>>(6)? != server.as_bytes() { return Err(rusqlite::Error::InvalidQuery); }
                    let user:Option<Vec<u8>> = row.get(2)?;
                    let (target,key) = if let Some(user) = user {
                        let account = AccountId::new(server,papo_api::Uuid::from_slice(&user).map_err(|_|rusqlite::Error::InvalidQuery)?);
                        let generation = u64::try_from(row.get::<_,i64>(5)?).map_err(|_|rusqlite::Error::InvalidQuery)?;
                        (RemovalTarget::Account(account),Some(SecretKey::new(account,CredentialGeneration::new(generation))))
                    } else { (RemovalTarget::Server(server),None) };
                    let mode = match row.get::<_,i64>(7)? {
                        0 => RemovalMode::Permanent, 1 => RemovalMode::SignOut,
                        _ => return Err(rusqlite::Error::InvalidQuery),
                    };
                    let push = PushCleanupStatus::decode(row.get(8)?)?;
                    let status = row.get::<_,Option<u16>>(10)?;
                    let push_failure = row.get::<_,Option<i64>>(9)?.map(|value| PushCleanupFailure::decode(value,status)).transpose()?;
                    Ok(RemovalJob {id:row.get(0)?,target,key,step:step(row.get(3)?)?,failure:row.get::<_,Option<i64>>(4)?.map(failure).transpose()?,mode,push,push_failure,logout_done:row.get(11)?,address})
                })?.collect()
        }).await?)
    }

    pub(crate) async fn mark_push(
        &self,
        id: i64,
        status: PushCleanupStatus,
        failure: Option<PushCleanupFailure>,
    ) -> Result<(), StorageError> {
        self.registry
            .writer
            .write(move |tx| {
                let (failure, http_status) = failure.map_or((None, None), |value| {
                    let (code, status) = value.encode();
                    (Some(code), status)
                });
                if tx.execute(
                "UPDATE removal_jobs SET push_state=?1,push_failure=?2,push_status=?3 WHERE id=?4",
                params![status as i64,failure,http_status,id],
            )? != 1 { return Err(StorageError::NotFound); }
                Ok(())
            })
            .await
    }

    pub(crate) async fn complete_logout(&self, id: i64) -> Result<(), StorageError> {
        self.registry
            .writer
            .write(move |tx| {
                if tx.execute("UPDATE removal_jobs SET logout_done=1 WHERE id=?", [id])? != 1 {
                    return Err(StorageError::NotFound);
                }
                Ok(())
            })
            .await
    }

    /// The explicit abandonment decision is one FULL commit. Secrets are erased by the
    /// existing local runner afterwards; a crash can never forget which choice was accepted.
    pub(crate) async fn mark_local_forget(&self, id: i64) -> Result<(), StorageError> {
        self.registry.writer.write(move |tx| {
            if tx.execute(
                "UPDATE removal_jobs SET push_state=4,push_failure=NULL,push_status=NULL,logout_done=1,step=CASE mode WHEN 1 THEN 0 ELSE step END,mode=0 WHERE id=? AND user_id IS NOT NULL",
                [id],
            )? != 1 { return Err(StorageError::NotFound); }
            Ok(())
        }).await
    }

    pub(super) async fn mark(
        &self,
        id: i64,
        step: RemovalStep,
        failure: Option<RemovalFailureKind>,
    ) -> Result<(), StorageError> {
        self.registry
            .writer
            .write(move |tx| {
                tx.execute(
                    "UPDATE removal_jobs SET step=?1,failure=?2 WHERE id=?3",
                    params![step as i64, failure.map(|f| f as i64), id],
                )?;
                Ok(())
            })
            .await
    }

    pub(super) async fn finalize(&self, job: RemovalJob) -> Result<(), StorageError> {
        self.registry.writer.write(move |tx| {
            match job.target {
                RemovalTarget::Account(account) => {
                    if job.mode == RemovalMode::SignOut {
                        // Reauthentication must never reuse the erased entry's key. Preserve
                        // the existing account and its children through a conflict UPDATE while
                        // SQLite advances the same AUTOINCREMENT owner used by add_account.
                        // Direct writes to sqlite_sequence remain forbidden by the writer.
                        if tx.execute(
                            "INSERT INTO accounts(server_id,user_id,username,position,created_at_us) SELECT server_id,user_id,username,position,created_at_us FROM accounts WHERE server_id=?1 AND user_id=?2 ON CONFLICT(server_id,user_id) DO UPDATE SET credential_generation=excluded.credential_generation,hidden=0,rotation_pending=0",
                            params![account.server().as_bytes(),account.user().as_bytes()],
                        )? != 1 { return Err(StorageError::NotFound); }
                    } else {
                        tx.execute("DELETE FROM accounts WHERE server_id=?1 AND user_id=?2",params![account.server().as_bytes(),account.user().as_bytes()])?;
                    }
                    tx.execute("DELETE FROM removal_jobs WHERE id=?",[job.id])?;
                }
                RemovalTarget::Server(server) => {
                    let pending = tx.query_row("SELECT 1 FROM removal_jobs WHERE server_id=? AND user_id IS NOT NULL LIMIT 1",[server.as_bytes()],|_|Ok(())).optional()?.is_some();
                    if !pending {
                        tx.execute("DELETE FROM removal_jobs WHERE id=?",[job.id])?;
                        tx.execute("DELETE FROM servers WHERE id=?",[server.as_bytes()])?;
                    }
                }
            }
            Ok(())
        }).await
    }
}

fn step(value: i64) -> rusqlite::Result<RemovalStep> {
    match value {
        0 => Ok(RemovalStep::StopSession),
        1 => Ok(RemovalStep::Secrets),
        2 => Ok(RemovalStep::Cache),
        3 => Ok(RemovalStep::MediaRefs),
        4 => Ok(RemovalStep::StateRows),
        5 => Ok(RemovalStep::Finalize),
        6 => Ok(RemovalStep::RemotePush),
        _ => Err(rusqlite::Error::InvalidQuery),
    }
}

fn failure(value: i64) -> rusqlite::Result<RemovalFailureKind> {
    match value {
        1 => Ok(RemovalFailureKind::SessionStop),
        2 => Ok(RemovalFailureKind::SecretTimeout),
        3 => Ok(RemovalFailureKind::Canceled),
        4 => Ok(RemovalFailureKind::SecretStore),
        5 => Ok(RemovalFailureKind::SecretUncertain),
        6 => Ok(RemovalFailureKind::CredentialState),
        7 => Ok(RemovalFailureKind::CacheIo),
        8 => Ok(RemovalFailureKind::MediaRefs),
        9 => Ok(RemovalFailureKind::FileTask),
        _ => Err(rusqlite::Error::InvalidQuery),
    }
}
