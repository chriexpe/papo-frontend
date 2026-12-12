//! On-demand generation-stamped profile batches; member listing and live invalidation belong to reconcile.

use std::{
    collections::{HashSet, VecDeque},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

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

/// Profile readers share one batch lane. A publication only examines requested people while
/// a REST response is outstanding, including intermediate changes that a watch coalesces.
#[derive(Default)]
pub(crate) struct ProfileBatches {
    lane: tokio::sync::Mutex<()>,
    active: Mutex<Weak<Pending>>,
    /// People asked for in this process, the most recent last, at most
    /// [`MAX_RECENT_PROFILES`]: the profiles a complete refresh reads again.
    recent: Mutex<VecDeque<Uuid>>,
}

/// How many recently requested profiles a complete refresh reads again: one profile batch,
/// which covers the cards and pages a client can have open.
pub(crate) const MAX_RECENT_PROFILES: usize = 50;

struct Pending {
    ids: Box<[Uuid]>,
    changed: AtomicBool,
}

impl ProfileBatches {
    fn remember(&self, ids: &[Uuid]) {
        let mut recent = self
            .recent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for id in ids {
            recent.retain(|held| held != id);
            recent.push_back(*id);
        }
        let excess = recent.len().saturating_sub(MAX_RECENT_PROFILES);
        recent.drain(..excess);
    }

    /// The people asked for most recently in this process, at most [`MAX_RECENT_PROFILES`].
    pub(crate) fn recent(&self) -> Vec<Uuid> {
        self.recent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .copied()
            .collect()
    }

    fn watch(&self, ids: &[Uuid]) -> Arc<Pending> {
        let batch = Arc::new(Pending {
            ids: ids.into(),
            changed: AtomicBool::new(false),
        });
        *self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Arc::downgrade(&batch);
        batch
    }

    pub(crate) fn observe(
        &self,
        previous: &crate::ResourceSnapshot,
        next: &crate::ResourceSnapshot,
    ) {
        let batch = self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .upgrade();
        if let Some(batch) = batch
            && !batch.changed.load(Ordering::Acquire)
            && batch.ids.iter().any(|&id| {
                previous.users.get(id).map(std::ptr::from_ref)
                    != next.users.get(id).map(std::ptr::from_ref)
                    || previous.profiles.get(id).map(std::ptr::from_ref)
                        != next.profiles.get(id).map(std::ptr::from_ref)
            })
        {
            batch.changed.store(true, Ordering::Release);
        }
    }
}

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
        let users: Vec<Uuid> = users
            .iter()
            .filter(|user| seen.insert(**user))
            .copied()
            .collect();
        self.inner.profile_batches.remember(&users);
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
            let _batch = self.inner.profile_batches.lane.lock().await;
            let batch_start = profiles.len();
            let guard = resource_commit::reserve(&self.inner).await;
            if !self.inner.resources.borrow().has_display_baseline {
                connection
                    .bootstrap_display(&self.inner, epoch.generation, &guard)
                    .await?;
            }
            let mut stamp =
                FetchStamp::capture(&self.inner, epoch.generation, Refetch::Partial).await?;
            let pending = self.inner.profile_batches.watch(ids);
            let mut avatars = AvatarChanges::new(self, ids);
            drop(guard);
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
            let guard = resource_commit::reserve(&self.inner).await;
            if pending.changed.load(Ordering::Acquire) || avatars.any_changed() {
                return Err(ClientError::Superseded);
            }
            drop(pending);
            stamp.rebase_profiles(&self.inner)?;
            resource_commit::commit(&self.inner, &connection, guard, stamp, fetched)
                .await?
                .require_current()?;
            self.keep_avatars(epoch, &profiles[batch_start..], &mut avatars)
                .await;
        }
        Ok(Generated {
            generation: epoch.generation,
            value: profiles,
        })
    }
}

impl Session {
    /// Applies the avatars of profile responses a complete refresh read again, after it
    /// committed: a replacement or a removal reaches the media store as it does on request.
    pub(crate) async fn keep_refreshed_avatars(&self, epoch: &Epoch, profiles: &[UserProfile]) {
        let ids: Vec<Uuid> = profiles
            .iter()
            .filter_map(|profile| profile.id.as_deref().and_then(|id| id.parse().ok()))
            .collect();
        let mut avatars = AvatarChanges::new(self, &ids);
        self.keep_avatars(epoch, profiles, &mut avatars).await;
    }

    /// Stores the avatar each admitted profile carries, or removes one it says is gone. A media
    /// failure is a disk fault; the profiles are read all the same.
    async fn keep_avatars(
        &self,
        epoch: &Epoch,
        profiles: &[UserProfile],
        changes: &mut AvatarChanges<'_>,
    ) {
        let media = &self.client.inner.media;
        for profile in profiles {
            let Some(user) = profile.id.as_deref().and_then(|id| id.parse().ok()) else {
                continue;
            };
            if let Err(error) = media
                .keep_avatar(self, epoch.generation, user, profile, || {
                    changes.current(user)
                })
                .await
            {
                crate::media::report_disk_fault(&self.client, &error);
            }
        }
    }
}

/// Only observations for this batch matter. A dropped broadcast conservatively invalidates it.
struct AvatarChanges<'a> {
    ids: &'a [Uuid],
    events: tokio::sync::broadcast::Receiver<crate::MediaSource>,
    changed: HashSet<Uuid>,
}

impl<'a> AvatarChanges<'a> {
    fn new(session: &Session, ids: &'a [Uuid]) -> Self {
        Self {
            ids,
            events: session.inner.media_changed.subscribe(),
            changed: HashSet::new(),
        }
    }

    fn any_changed(&mut self) -> bool {
        use tokio::sync::broadcast::error::TryRecvError;
        loop {
            match self.events.try_recv() {
                Ok(crate::MediaSource::UserAvatar { user }) if self.ids.contains(&user) => {
                    self.changed.insert(user);
                }
                Ok(_) => {}
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Closed | TryRecvError::Lagged(_)) => {
                    self.changed.extend(self.ids);
                    break;
                }
            }
        }
        !self.changed.is_empty()
    }

    fn current(&mut self, user: Uuid) -> bool {
        self.any_changed();
        !self.changed.contains(&user)
    }
}
