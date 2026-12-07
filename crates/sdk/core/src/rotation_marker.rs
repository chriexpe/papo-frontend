//! The durable mark of an account's credential rotation in flight; when to set and clear
//! it belongs to session renewal.
//!
//! A rotation replaces the server's token before the new cookie reaches the secret store.
//! If the client stops in between, the stored cookie is a replaced token, which the
//! backend still turns into the current one at `/auth/refresh` but treats as reuse
//! anywhere else once the grace minute has passed, revoking every session of the user.
//! The mark tells the next start to refresh first.

use crate::{AccountId, Registry, StorageError};
use rusqlite::{OptionalExtension, params};
use std::sync::Arc;

impl Registry {
    /// Sets or clears `id`'s mark; set, it is committed before the refresh is sent.
    /// A missing account has nothing to mark.
    pub(crate) async fn set_rotation_pending(
        &self,
        id: AccountId,
        pending: bool,
    ) -> Result<(), StorageError> {
        self.writer
            .write(move |tx| {
                tx.execute(
                    "UPDATE accounts SET rotation_pending=?3 WHERE server_id=?1 AND user_id=?2",
                    params![id.server().as_bytes(), id.user().as_bytes(), pending],
                )?;
                Ok(())
            })
            .await
    }

    /// Whether `id` has a rotation in flight; false for a missing account.
    pub(crate) async fn rotation_pending(&self, id: AccountId) -> Result<bool, StorageError> {
        let lease = Arc::clone(&self.lease);
        Ok(self
            .readers
            .query(self.path.clone(), move |tx| {
                let _lease = lease;
                Ok(tx
                    .query_row(
                        "SELECT rotation_pending FROM accounts WHERE server_id=?1 AND user_id=?2",
                        params![id.server().as_bytes(), id.user().as_bytes()],
                        |row| row.get::<_, bool>(0),
                    )
                    .optional()?
                    .unwrap_or(false))
            })
            .await?)
    }
}
