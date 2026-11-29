//! On-demand generation-stamped profile batches; member listing and live invalidation belong to reconcile.

use std::collections::HashSet;

use papo_api::{
    Uuid,
    wire::{ProfileBatchRequest, UserProfile},
};

use crate::{
    ClientError, Generated, Session,
    generation::Epoch,
    history::access::Refetch,
    reconcile::ResourceConnection,
    resource_admission::Admission,
    resource_commit::{self, FetchResult, FetchStamp},
    resources::AdmittedMutation,
};

impl Session {
    /// Fetches up to 1000 requested IDs in batches of at most 50, deduplicating IDs.
    /// Results and cache publication are fenced by the requesting connection generation.
    /// Shared snapshots retain metadata only. Inline avatar blobs stay in the returned owned response.
    /// # Errors
    /// Returns revoked/stale generations, identity, transport or rebuildable storage failures.
    pub async fn profiles(
        &self,
        users: &[Uuid],
    ) -> Result<Generated<Vec<UserProfile>>, ClientError> {
        if users.len() > 1000 {
            return Err(ClientError::ProfileLimit);
        }
        let mut seen = HashSet::new();
        let users = users
            .iter()
            .filter(|user| seen.insert(**user))
            .copied()
            .collect();
        let session = self.clone();
        let token = self.inner.tasks.token();
        self.client
            .dispatch(async move {
                let _token = token;
                let epoch = session.inner.epochs.current();
                session.inner.epochs.validate(epoch.generation)?;
                tokio::select! {
                    biased;
                    () = session.inner.root.cancelled() => Err(ClientError::Closed),
                    () = epoch.cancel.cancelled() => Err(ClientError::Superseded),
                    result = session.fetch_profiles(&epoch, users) => result,
                }
            })
            .await
    }

    async fn fetch_profiles(
        &self,
        epoch: &Epoch,
        users: Vec<Uuid>,
    ) -> Result<Generated<Vec<UserProfile>>, ClientError> {
        let rest = crate::scoped_request::authenticated(self, epoch).await?;
        let cache = self.client.inner.caches.open(self.account()).await?;
        let connection = ResourceConnection {
            client: self.client.clone(),
            rest,
            cache,
        };
        let mut profiles = Vec::new();
        for ids in users.chunks(50) {
            let batch_start = profiles.len();
            let guard = resource_commit::reserve(&self.inner).await;
            if !self.inner.resources.borrow().has_display_baseline {
                connection
                    .bootstrap_display(&self.inner, epoch.generation, &guard)
                    .await?;
            }
            let stamp =
                FetchStamp::capture(&self.inner, epoch.generation, Refetch::Partial).await?;
            let request = ProfileBatchRequest {
                ids: ids.iter().map(ToString::to_string).collect(),
            };
            let response = self
                .client
                .inner
                .request(connection.rest.profiles(&request))
                .await;
            let fetched: FetchResult = (|| {
                let mut batch = response?.profiles;
                let metadata = batch.as_mut().map(|profiles| {
                    profiles
                        .iter_mut()
                        .map(|profile| {
                            let avatar = profile.avatar_blob.take();
                            let retained = profile.clone();
                            profile.avatar_blob = avatar;
                            retained
                        })
                        .collect()
                });
                let batch_facts = Admission::new(&self.inner).profiles(ids, metadata)?;
                profiles.extend(batch.into_iter().flatten());
                Ok(AdmittedMutation {
                    profiles: vec![batch_facts],
                    ..Default::default()
                })
            })();
            if fetched.is_ok() {
                // Still under the resource serial, so ordered against an avatar change event.
                self.keep_avatars(epoch, &profiles[batch_start..]).await;
            }
            resource_commit::commit(&self.inner, &connection, guard, stamp, fetched)
                .await?
                .require_current()?;
        }
        Ok(Generated {
            generation: epoch.generation,
            value: profiles,
        })
    }
}

impl Session {
    /// Stores the avatar each admitted profile carries, or removes one it says is gone. A media
    /// failure is a disk fault; the profiles are read all the same.
    async fn keep_avatars(&self, epoch: &Epoch, profiles: &[UserProfile]) {
        let media = &self.client.inner.media;
        for profile in profiles {
            let Some(user) = profile.id.as_deref().and_then(|id| id.parse().ok()) else {
                continue;
            };
            if let Err(error) = media
                .keep_avatar(self, epoch.generation, user, profile)
                .await
            {
                crate::media::report_disk_fault(&self.client, &error);
            }
        }
    }
}
