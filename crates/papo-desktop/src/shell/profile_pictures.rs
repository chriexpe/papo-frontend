//! Profile-card metadata and its banner. The avatar uses the shared picture cache, decoded
//! at card resolution for both the card and its row; the banner has its own source and size.

use super::{
    Shell,
    avatar_reads::{CARD_PHOTO_PT, Read, read_avatar},
    pictures::Whose,
    staged_files::decoded,
};
use crate::{avatar_photos::AvatarOwner, sdk_bridge::Updates};
use papo_sdk::{AccountId, MediaSource, Session, Uuid};
use rune::{Image, ImageCache};
use std::sync::Arc;

const BANNER_DECODE_PT: f32 = 600.0;
// A single square banner stays within the decoded working set even at unusually high DPI.
const BANNER_MAX_PX: f32 = 1600.0;

/// Captures one card refresh before it leaves the shell. The cache validates its ticket
/// separately for the avatar and the banner, since an avatar can change during the profile GET.
pub(super) struct PictureRead {
    whose: Whose,
    user: Uuid,
    ticket: u64,
    updates: Updates<Shell>,
    images: Arc<ImageCache>,
    scale: f32,
}

impl PictureRead {
    pub(super) async fn run(self, session: &Session) {
        self.show(session, Read::Held).await;
        if session.profiles(&[self.user]).await.is_err() {
            let owner = session.clone();
            self.updates.send(move |shell| {
                if !owner.is_closed() {
                    shell.pictures.card_failed(&self.whose, self.ticket);
                }
                false
            });
            return;
        }
        self.show(session, Read::First).await;
    }

    async fn show(&self, session: &Session, how: Read) {
        let photo = read_avatar(
            session,
            self.whose.1.source(),
            how,
            &self.images,
            CARD_PHOTO_PT,
            self.scale,
        )
        .await;
        let (whose, ticket, owner) = (self.whose.clone(), self.ticket, session.clone());
        let failed = photo.is_err();
        self.updates.send(move |shell| {
            !owner.is_closed()
                && shell
                    .pictures
                    .landed_avatar(&whose, ticket, photo.ok(), failed)
        });

        let banner = self.banner(session).await;
        let (whose, owner) = (self.whose.clone(), session.clone());
        self.updates.send(move |shell| {
            !owner.is_closed() && shell.pictures.landed_banner(&whose, ticket, banner)
        });
    }

    async fn banner(&self, session: &Session) -> Option<Image> {
        let source = session
            .subscribe_resources()
            .borrow()
            .profiles
            .get(self.user)
            .and_then(|profile| profile.banner_media.clone())
            .filter(|id| !id.is_empty())?;
        let data = session
            .media()
            .fetch(MediaSource::Blob(source))
            .await
            .ok()?;
        Some(
            decoded(self.images.load_scaled(
                data.value.bytes,
                BANNER_DECODE_PT,
                self.scale.min(BANNER_MAX_PX / BANNER_DECODE_PT),
            ))
            .await,
        )
    }
}

impl Shell {
    pub(crate) fn want_pictures(&mut self, account: AccountId, user: Uuid) {
        if self.sdk.is_none() || self.images.is_none() {
            return;
        }
        let whose = (account, AvatarOwner::User(user));
        if let Some(ticket) = self.pictures.ask_card(&whose, false)
            && let Some(session) = self.pictures.session(account)
        {
            self.start_card(&session, user, ticket);
        }
    }

    pub(super) fn start_card(&self, session: &Session, user: Uuid, ticket: u64) {
        let Some(sdk) = &self.sdk else { return };
        if let Some(read) = self.picture_read(session.account(), user, ticket) {
            let session = session.clone();
            sdk.run(move |_| async move {
                read.run(&session).await;
            });
        }
    }

    pub(super) fn own_picture_read(&mut self, account: AccountId) -> Option<PictureRead> {
        let whose = (account, AvatarOwner::User(account.user()));
        let ticket = self.pictures.ask_card(&whose, true)?;
        self.picture_read(account, account.user(), ticket)
    }

    fn picture_read(&self, account: AccountId, user: Uuid, ticket: u64) -> Option<PictureRead> {
        let updates = self.sdk.as_ref()?.updates();
        let images = Arc::clone(self.images.as_ref()?);
        let whose = (account, AvatarOwner::User(user));
        Some(PictureRead {
            ticket,
            whose,
            user,
            updates,
            images,
            scale: self.scale,
        })
    }
}
