//! Explicit remote cleanup of a hidden account. Local purge uses `RemovalJobs`; this path
//! retains only its original credential scope and never restores a normal session.

use super::{
    PushCleanupFailure as Failure, PushCleanupStatus as Status, RemovalJob, RemovalMode,
    RemovalStep, RemovalTarget,
};
use crate::{
    ClientError, ClientHandle,
    auth::credential_owner::CleanupCredential,
    notifications::push::{
        self,
        record::{Fence, Phase, fingerprint},
    },
};

impl ClientHandle {
    pub(crate) async fn cleanup_removal(
        &self,
        id: i64,
        retry_unknown: bool,
    ) -> Result<Option<Status>, ClientError> {
        let push = self.inner.push.serial.lock().await;
        let Some(job) = self
            .inner
            .removals
            .pending()
            .await?
            .into_iter()
            .find(|job| job.id == id)
        else {
            return Ok(None);
        };
        if job.step != RemovalStep::RemotePush {
            return Err(ClientError::RemovalPending { job_id: id });
        }
        let key = job.key.ok_or(ClientError::NotFound)?;
        let records = self
            .inner
            .registry
            .push_records(key.account().server())
            .await?;
        let removed = records
            .iter()
            .any(|entry| entry.key == key && entry.phase == Phase::Deleted);
        let tracked = records
            .into_iter()
            .find(|entry| entry.key == key && entry.active());
        let status = if job.push == Status::LocallyForgotten {
            Status::LocallyForgotten
        } else if let Some(registration) = tracked {
            if !retry_unknown
                && (registration.fence != Fence::None
                    || matches!(
                        registration.phase,
                        Phase::Unknown | Phase::Registering | Phase::Deleting
                    ))
            {
                self.inner
                    .removals
                    .mark_push(id, Status::Unknown, Some(Failure::Unavailable))
                    .await?;
                Status::Unknown
            } else {
                match self.clean_registration(&job, registration).await {
                    Ok(status) => status,
                    Err(error) => {
                        let records = self
                            .inner
                            .registry
                            .push_records(key.account().server())
                            .await?;
                        let uncertain = records.iter().any(|entry| {
                            entry.key == key
                                && (entry.fence != Fence::None
                                    || matches!(
                                        entry.phase,
                                        Phase::Unknown | Phase::Registering | Phase::Deleting
                                    ))
                        });
                        let status = if job.push == Status::Unknown || uncertain {
                            Status::Unknown
                        } else {
                            Status::Pending
                        };
                        self.inner
                            .removals
                            .mark_push(id, status, Some(failure(&error)))
                            .await?;
                        status
                    }
                }
            }
        } else {
            // No tracked row is weaker than remote absence. A prior successful cleanup is
            // retained in the job; it must not become an invented fresh confirmation.
            let status = if job.push == Status::Removed || removed {
                Status::Removed
            } else {
                Status::NoTrackedRegistration
            };
            self.inner.removals.mark_push(id, status, None).await?;
            status
        };
        // The client-wide push owner guards registration state only; the remote logout and
        // local journal work below must not stall other accounts' registrations behind them.
        drop(push);
        let logout = if status.permits_local_finalization()
            && job.mode == RemovalMode::SignOut
            && !job.logout_done
        {
            let result = self.logout_cleanup(&job).await;
            // With no remaining push recovery, sign-out retains its existing best-effort
            // remote-cookie semantics. Local erasure still runs and uncertainty is returned.
            self.inner.removals.complete_logout(id).await?;
            result
        } else {
            Ok(())
        };
        let _mutation = self.inner.mutation.lock().await;
        self.inner.removals.resume().await?;
        self.inner.publish_registry().await?;
        logout?;
        Ok(Some(status))
    }

    async fn clean_registration(
        &self,
        job: &RemovalJob,
        registration: push::record::Registration,
    ) -> Result<Status, ClientError> {
        let key = job.key.ok_or(ClientError::NotFound)?;
        if registration.key != key {
            return Err(ClientError::InvalidAuth);
        }
        let credential = CleanupCredential::open(self.clone(), job.address.clone(), key).await?;
        let device = credential.device().await?.ok_or(ClientError::InvalidAuth)?;
        if device.token.trim() != device.token
            || fingerprint(&device.token) != registration.fingerprint
        {
            return Err(ClientError::InvalidAuth);
        }
        let rest = credential.authenticated().await?;
        let (settled, response) = push::delete(self, registration, &rest, &device).await?;
        let status = if settled.phase == Phase::Deleted {
            Status::Removed
        } else if settled.phase == Phase::Unknown {
            Status::Unknown
        } else {
            Status::Pending
        };
        let cause = if status == Status::Removed {
            None
        } else if push::answer(&response, true) == push::record::Answer::Acknowledged {
            // A replay's acknowledgment is not a new refusal and does not erase the
            // original uncertain attempt's evidence.
            job.push_failure.or(Some(Failure::Unavailable))
        } else {
            response.as_ref().err().map(failure)
        };
        self.inner.removals.mark_push(job.id, status, cause).await?;
        Ok(status)
    }

    async fn logout_cleanup(&self, job: &RemovalJob) -> Result<(), ClientError> {
        let key = job.key.ok_or(ClientError::NotFound)?;
        let credential = CleanupCredential::open(self.clone(), job.address.clone(), key).await?;
        let rest = credential.authenticated().await?;
        self.inner.request(rest.logout()).await
    }

    /// Makes one explicit remote cleanup attempt for the exact pending job. An older Unknown
    /// remains Unknown even if this replay is acknowledged; the token-reuse fence survives.
    /// # Errors
    /// Returns missing job, unfinished local purge, storage/credential failures, or logout failure.
    /// Definite push refusals and ambiguous writes remain typed in the returned/published status.
    pub async fn retry_push_cleanup(&self, job_id: i64) -> Result<Status, ClientError> {
        let this = self.clone();
        self.dispatch(async move {
            this.cleanup_removal(job_id, true)
                .await?
                .ok_or(ClientError::NotFound)
        })
        .await
    }

    /// Explicitly abandons remote cleanup and removes retained secrets/local data. The minimum
    /// non-secret stale-write fence remains; this never asserts remote erasure or enables push.
    /// For a server finalizer the choice applies to its unfinished account jobs.
    /// # Errors
    /// Returns missing job or local storage failure. Local `SecretStore` uncertainty remains a pending
    /// typed cleanup failure until fenced erasure succeeds; normal account restoration stays closed.
    pub async fn forget_removal_locally(&self, job_id: i64) -> Result<(), ClientError> {
        let this = self.clone();
        self.dispatch(async move {
            let _push = this.inner.push.serial.lock().await;
            let _mutation = this.inner.mutation.lock().await;
            let jobs = this.inner.removals.pending().await?;
            let target = jobs.iter().find(|job| job.id == job_id).ok_or(ClientError::NotFound)?.target;
            for job in jobs.iter().filter(|job| match target {
                RemovalTarget::Account(_) => job.id == job_id,
                RemovalTarget::Server(server) => matches!(job.target,RemovalTarget::Account(account) if account.server() == server),
            }) {
                this.inner.removals.mark_local_forget(job.id).await?;
            }
            this.inner.removals.resume().await?;
            this.inner.publish_registry().await
        }).await
    }
}

fn failure(error: &ClientError) -> Failure {
    match error {
        ClientError::Api(papo_api::Error::NotDispatched) => Failure::NotDispatched,
        ClientError::Api(
            papo_api::Error::Problem {
                status: status @ 400..=499,
                ..
            }
            | papo_api::Error::Http {
                status: status @ 400..=499,
            },
        ) if *status != 408 => Failure::Rejected { status: *status },
        ClientError::Secret(_) => Failure::Credential,
        ClientError::SignedOut => Failure::Authentication,
        ClientError::Identity | ClientError::InvalidAuth => Failure::InvalidRecovery,
        _ => Failure::Unavailable,
    }
}
