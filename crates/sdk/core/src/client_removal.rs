//! Client removal/sign-out admission. The mutation lock covers hiding and local revocation,
//! never remote cleanup; the existing journal and push owner retain recovery authority.

use crate::{
    AccountId, ClientError, ClientHandle, ServerId, Session,
    removal::{PushCleanupStatus, RemovalJob, RemovalStep, RemovalTarget},
};
use std::sync::Arc;

impl ClientHandle {
    /// Hides a server and revokes its accounts before recoverable cleanup. A successful return
    /// acknowledges admission; pending external cleanup remains in the registry's removal jobs.
    /// # Errors
    /// Returns closed, missing identity or durable failures; no remote ambiguity is treated as success.
    pub async fn remove_server(&self, id: ServerId) -> Result<(), ClientError> {
        self.remove_server_when(id, false).await.map(|_| ())
    }

    /// Removes an abandoned saved server only if it still has no visible account.
    /// # Errors
    /// Returns closed, missing identity or durable failures. The check and hiding commit together.
    pub async fn remove_server_if_empty(&self, id: ServerId) -> Result<bool, ClientError> {
        self.remove_server_when(id, true).await
    }

    async fn remove_server_when(
        &self,
        id: ServerId,
        only_empty: bool,
    ) -> Result<bool, ClientError> {
        let this = self.clone();
        self.dispatch(async move {
            let jobs = {
                let _mutation = this.inner.mutation.lock().await;
                if !this.inner.removals.begin_server_when(id,only_empty).await? { return Ok(false); }
                let jobs = this.inner.removals.pending().await?;
                for job in &jobs {
                    if let RemovalTarget::Account(account) = job.target
                        && account.server() == id { this.inner.pool.fence(account); }
                }
                this.inner.pool.retire_server(id);
                this.inner.publish_registry().await?;
                let jobs = this.inner.removals.resume().await?;
                this.inner.publish_registry().await?;
                jobs.into_iter().filter(|job| matches!(job.target,RemovalTarget::Account(account) if account.server() == id)).collect()
            };
            this.start_cleanup(jobs).await?;
            Ok(true)
        }).await
    }

    /// Hides and revokes the exact account, purges local private state, then attempts tracked
    /// remote cleanup. Pending/Unknown retains only cleanup credentials and non-secret journal data.
    /// # Errors
    /// Returns closed, missing identity or durable failures. External failures remain observable.
    pub async fn remove_account(&self, account: AccountId) -> Result<(), ClientError> {
        let this = self.clone();
        self.dispatch(async move {
            let jobs = {
                let _mutation = this.inner.mutation.lock().await;
                this.inner.removals.begin_account(account).await?;
                this.inner.pool.fence(account);
                this.inner.publish_registry().await?;
                let jobs = this.inner.removals.resume().await?;
                this.inner.publish_registry().await?;
                jobs.into_iter()
                    .filter(|job| job.target == RemovalTarget::Account(account))
                    .collect()
            };
            this.start_cleanup(jobs).await
        })
        .await
    }

    async fn start_cleanup(&self, jobs: Vec<RemovalJob>) -> Result<(), ClientError> {
        for job in jobs {
            if job.step == RemovalStep::RemotePush {
                // Initial removal is not permission to replay an already Unknown write.
                let _ = self.cleanup_removal(job.id, false).await?;
            }
        }
        Ok(())
    }

    /// Resumes idempotent local cleanup only. Remote Unknown requires the separate explicit
    /// `retry_push_cleanup` or `forget_removal_locally` action.
    /// # Errors
    /// Returns closed or durable journal failures; external local failures remain published.
    pub async fn retry_removals(&self) -> Result<(), ClientError> {
        let this = self.clone();
        self.dispatch(async move {
            let _mutation = this.inner.mutation.lock().await;
            this.inner.removals.resume().await?;
            this.inner.publish_registry().await
        })
        .await
    }

    pub(crate) async fn sign_out(&self, session: Session) -> Result<(), ClientError> {
        let this = self.clone();
        self.dispatch(async move {
            let job_id = {
                let _mutation = this.inner.mutation.lock().await;
                if !this
                    .inner
                    .pool
                    .get(session.account())
                    .is_some_and(|inner| Arc::ptr_eq(&inner, &session.inner))
                {
                    return Err(ClientError::Closed);
                }
                this.inner
                    .removals
                    .begin_sign_out(session.account())
                    .await?;
                let _ = session
                    .inner
                    .calls
                    .end_active(crate::CallEndReason::LoggedOut, Some(&this.inner.runtime));
                this.inner.pool.fence(session.account());
                this.inner.publish_registry().await?;
                let jobs = this.inner.removals.resume().await?;
                this.inner.publish_registry().await?;
                jobs.into_iter()
                    .find(|job| job.target == RemovalTarget::Account(session.account()))
                    .ok_or(ClientError::NotFound)?
                    .id
            };
            match this.cleanup_removal(job_id, false).await? {
                Some(PushCleanupStatus::Pending | PushCleanupStatus::Unknown) => {
                    Err(ClientError::RemovalPending { job_id })
                }
                _ => Ok(()),
            }
        })
        .await
    }
}
