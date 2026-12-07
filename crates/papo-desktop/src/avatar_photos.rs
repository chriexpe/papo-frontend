//! The photos people's avatars show outside the profile cards (`docs/design.md` §10): what
//! views draw from, one cheap snapshot keyed by account and whose picture it is: a person's,
//! a webhook's or a bridged author's. One without a photo, or whose photo has not landed,
//! keeps the letter tile.
//!
//! Reading the photos is `shell::avatar_reads`'; the profile cards read their own, banner
//! included (`shell::profile_pictures`).

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use papo_sdk::{AccountId, Message, Uuid};
pub(crate) use papo_sdk_ui::AvatarOwner;
use rune::{El, Pixels, SurfaceFit};

/// The side a photo is decoded to fit, in points: the largest avatar outside the cards
/// (Comfortable's message rows).
pub(crate) const AVATAR_PHOTO_DECODE_PT: f32 = 40.0;

/// A person's decoded photo.
#[derive(Clone, Debug)]
pub(crate) struct AvatarPhoto(Pixels);

impl AvatarPhoto {
    pub(crate) fn new(pixels: Pixels) -> Self {
        Self(pixels)
    }

    pub(crate) fn pixels(&self) -> &Pixels {
        &self.0
    }
}

impl PartialEq for AvatarPhoto {
    /// The same photo: the same pixels.
    fn eq(&self, other: &Self) -> bool {
        self.0.signature() == other.0.signature()
    }
}

impl Eq for AvatarPhoto {}

impl Hash for AvatarPhoto {
    /// Hashes as [`PartialEq`] compares, so a photo can be part of a row's `memo` version: the
    /// row redraws as it lands.
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.signature().hash(state);
    }
}

/// Every photo read so far, by the account that sees it and whose it is.
#[derive(Clone, Default)]
pub(crate) struct AvatarPhotos(Arc<HashMap<(AccountId, AvatarOwner), AvatarPhoto>>);

impl AvatarPhotos {
    /// `owner`'s photo as `account` sees it, once landed.
    pub(crate) fn get(&self, account: AccountId, owner: &AvatarOwner) -> Option<&AvatarPhoto> {
        self.0.get(&(account, owner.clone()))
    }

    /// Person `user`'s photo as `account` sees it, once landed.
    pub(crate) fn user(&self, account: AccountId, user: Uuid) -> Option<&AvatarPhoto> {
        self.get(account, &AvatarOwner::User(user))
    }

    /// The photo `message`'s avatar shows, as `account` sees it, once landed.
    pub(crate) fn of_message(&self, account: AccountId, message: &Message) -> Option<&AvatarPhoto> {
        self.get(account, &AvatarOwner::of_message(message)?)
    }

    /// `owner`'s photo becomes `photo`, or goes. Returns whether that changed what shows.
    pub(crate) fn set(
        &mut self,
        account: AccountId,
        owner: AvatarOwner,
        photo: Option<AvatarPhoto>,
    ) -> bool {
        let key = (account, owner);
        if self.0.get(&key) == photo.as_ref() {
            return false;
        }
        let photos = Arc::make_mut(&mut self.0);
        match photo {
            Some(photo) => photos.insert(key, photo),
            None => photos.remove(&key),
        };
        true
    }
}

/// `tile`, a square rounded by `radius_pt`, showing `photo` to its edges, or `letter` in its
/// middle without one.
pub(crate) fn photo_or_letter(
    tile: El,
    photo: Option<&Pixels>,
    radius_pt: f32,
    letter: impl FnOnce() -> El,
) -> El {
    match photo {
        Some(photo) => tile
            .clip_rounded(radius_pt)
            .pixels_fit(photo, SurfaceFit::Fill),
        None => tile.center().child(letter()),
    }
}
