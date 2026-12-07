//! The SDK's scoped avatar changes and reads of wanted row or card photos. Each session
//! owns one change subscription; the picture cache owns admission, pixels and request fences.

use std::collections::HashMap;
use std::sync::Arc;

use papo_sdk::{AccountId, ClientHandle, MediaError, MediaSource, Session, Uuid};
use rune::{Image, ImageCache};
use tokio::sync::broadcast::error::RecvError;

use super::{Shell, pictures::Whose, staged_files::decoded};
use crate::avatar_photos::{AVATAR_PHOTO_DECODE_PT, AvatarOwner, AvatarPhotos};
use crate::sdk_bridge::Updates;

pub(super) const CARD_PHOTO_PT: f32 = 160.0;

/// A held-only read gives the profile card its immediate local preview.
#[derive(Clone, Copy)]
pub(super) enum Read {
    Held,
    First,
    Changed,
}

pub(super) async fn read_avatar(
    session: &Session,
    source: MediaSource,
    how: Read,
    images: &ImageCache,
    size_pt: f32,
    scale: f32,
) -> Result<Image, MediaError> {
    let media = session.media();
    let data = match how {
        Read::First => media.fetch(source).await,
        Read::Held => media.cached(source).await,
        Read::Changed => match media.cached(source.clone()).await {
            Err(MediaError::Unavailable) => media.fetch(source).await,
            value => value,
        },
    }?;
    Ok(decoded(images.load_scaled(data.value.bytes, size_pt, scale.min(1024.0 / size_pt))).await)
}

pub(super) async fn watch(client: ClientHandle, updates: Updates<Shell>) {
    let retired = updates.clone();
    crate::session_tasks::run(
        client,
        move |session| {
            let updates = updates.clone();
            let account = session.account();
            let mut changes = session.media().changed_sources();
            let opened = session.clone();
            updates.send(move |shell| {
                for (whose, ticket, card) in shell.pictures.opened(opened.clone()) {
                    if card {
                        if let AvatarOwner::User(user) = whose.1 {
                            shell.start_card(&opened, user, ticket);
                        }
                    } else {
                        shell.start_avatar(whose, ticket, false, Read::First);
                    }
                }
                false
            });
            async move {
                loop {
                    let source = match changes.recv().await {
                        Ok(source) => Some(source),
                        Err(RecvError::Lagged(_)) => None,
                        Err(RecvError::Closed) => return,
                    };
                    let owner = session.clone();
                    updates.send(move |shell| {
                        if !owner.is_closed() {
                            let wanted = shell.pictures.changed(account, source.as_ref());
                            shell.refresh_avatars(account, wanted);
                        }
                        false
                    });
                }
            }
        },
        move |account| retired.send(move |shell| shell.pictures.closed(account)),
    )
    .await;
}

impl Shell {
    pub(crate) fn avatar_photos(&self) -> AvatarPhotos {
        self.pictures.photos()
    }

    pub(super) fn want_avatars(
        &mut self,
        account: AccountId,
        owners: impl IntoIterator<Item = impl Into<AvatarOwner>>,
    ) {
        if self.sdk.is_none() || self.images.is_none() {
            return;
        }
        for owner in owners {
            let whose = (account, owner.into());
            if let Some(ticket) = self.pictures.ask_avatar(&whose) {
                self.start_avatar(whose, ticket, false, Read::First);
            }
        }
    }

    pub(super) fn want_avatars_of(&mut self, people: impl IntoIterator<Item = (AccountId, Uuid)>) {
        let mut accounts: HashMap<AccountId, Vec<Uuid>> = HashMap::new();
        for (account, user) in people {
            accounts.entry(account).or_default().push(user);
        }
        for (account, users) in accounts {
            self.want_avatars(account, users);
        }
    }

    pub(super) fn avatars_reconnected(&mut self, account: AccountId) {
        self.refresh_avatars(account, self.pictures.retry(account));
    }

    fn refresh_avatars(&mut self, account: AccountId, owners: Vec<AvatarOwner>) {
        for owner in owners {
            let whose = (account, owner);
            if let Some((ticket, card)) = self.pictures.refresh(&whose) {
                self.start_avatar(whose, ticket, card, Read::Changed);
            }
        }
    }

    fn start_avatar(&self, whose: Whose, ticket: u64, card: bool, how: Read) {
        let (Some(sdk), Some(images)) = (&self.sdk, &self.images) else {
            return;
        };
        let Some(session) = self.pictures.session(whose.0) else {
            return;
        };
        let updates = sdk.updates();
        let images = Arc::clone(images);
        let scale = self.scale;
        let size = if card {
            CARD_PHOTO_PT
        } else {
            AVATAR_PHOTO_DECODE_PT
        };
        sdk.run(move |_| async move {
            let result = read_avatar(&session, whose.1.source(), how, &images, size, scale).await;
            let failed = result.is_err();
            updates.send(move |shell| {
                !session.is_closed()
                    && shell
                        .pictures
                        .landed_avatar(&whose, ticket, result.ok(), failed)
            });
        });
    }
}
