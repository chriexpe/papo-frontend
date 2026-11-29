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

use papo_sdk::{AccountId, MediaSource, Message, Uuid};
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

/// Whose picture an avatar shows.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum AvatarOwner {
    /// A person: their profile photo.
    User(Uuid),
    /// A webhook posting under its own name: its picture.
    Webhook(Uuid),
    /// An author bridged from elsewhere whose bridge names a picture on another site.
    ///
    /// Temporary, until the server relays every such picture (B-038): it is fetched from that
    /// site, without the account's session but with the reader's IP address, which
    /// `docs/design.md` §15 otherwise rules out. A picture the server already relays is a
    /// [`AvatarOwner::User`] or [`AvatarOwner::Webhook`].
    Bridged(Arc<str>),
}

impl AvatarOwner {
    /// Where the SDK reads the picture from.
    pub(crate) fn source(&self) -> MediaSource {
        match self {
            AvatarOwner::User(user) => MediaSource::UserAvatar { user: *user },
            AvatarOwner::Webhook(webhook) => MediaSource::WebhookAvatar { webhook: *webhook },
            AvatarOwner::Bridged(address) => MediaSource::External(address.to_string()),
        }
    }

    /// Whose picture `source` is, for a picture that changes under one key.
    pub(crate) fn of_source(source: &MediaSource) -> Option<AvatarOwner> {
        match source {
            MediaSource::UserAvatar { user } => Some(AvatarOwner::User(*user)),
            MediaSource::WebhookAvatar { webhook } => Some(AvatarOwner::Webhook(*webhook)),
            _ => None,
        }
    }

    /// Whose picture `message`'s avatar shows: a bridged author's own (none when the bridge
    /// names none), else the webhook's that posted it, else its author's.
    pub(crate) fn of_message(message: &Message) -> Option<AvatarOwner> {
        if let Some(external) = &message.external_author {
            return external
                .avatar_url
                .as_deref()
                .and_then(AvatarOwner::bridged);
        }
        if let Some(webhook) = &message.webhook_id {
            return Uuid::parse_str(webhook).ok().map(AvatarOwner::Webhook);
        }
        message
            .author_id
            .as_deref()
            .and_then(|author| Uuid::parse_str(author).ok())
            .map(AvatarOwner::User)
    }
}

impl AvatarOwner {
    /// The picture at `address`, as a bridge names it: the server's own avatar routes
    /// (`/webhooks/{id}/avatar`, `/users/{id}/avatar`) read through the SDK's relayed sources,
    /// an address on another site directly, anything else not at all.
    fn bridged(address: &str) -> Option<AvatarOwner> {
        if address.starts_with("https://") {
            return Some(AvatarOwner::Bridged(address.into()));
        }
        let path = address.strip_prefix('/')?.strip_suffix("/avatar")?;
        let (kind, id) = path.split_once('/')?;
        let id = Uuid::parse_str(id).ok()?;
        match kind {
            "webhooks" => Some(AvatarOwner::Webhook(id)),
            "users" => Some(AvatarOwner::User(id)),
            _ => None,
        }
    }
}

impl From<Uuid> for AvatarOwner {
    fn from(user: Uuid) -> Self {
        AvatarOwner::User(user)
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

#[cfg(test)]
mod tests {
    //! Whose picture a message's avatar shows.
    use super::*;

    fn message(author: u128) -> Message {
        Message {
            author_id: Some(Uuid::from_u128(author).to_string()),
            ..Message::default()
        }
    }

    #[test]
    fn a_persons_message_shows_their_photo() {
        assert_eq!(
            AvatarOwner::of_message(&message(7)),
            Some(AvatarOwner::User(Uuid::from_u128(7)))
        );
    }

    #[test]
    fn a_webhooks_message_shows_the_webhooks_picture() {
        let webhook = Uuid::from_u128(9);
        let sent = Message {
            webhook_id: Some(webhook.to_string()),
            ..message(7)
        };
        assert_eq!(
            AvatarOwner::of_message(&sent),
            Some(AvatarOwner::Webhook(webhook))
        );
    }

    #[test]
    fn a_bridged_author_shows_the_picture_their_bridge_names_over_the_webhooks() {
        let bridged = Message {
            external_author: Some(papo_sdk::ExternalAuthor {
                avatar_url: Some("https://cdn.example.invalid/a.png".into()),
                ..Default::default()
            }),
            webhook_id: Some(Uuid::from_u128(9).to_string()),
            ..message(7)
        };
        assert_eq!(
            AvatarOwner::of_message(&bridged),
            Some(AvatarOwner::Bridged(
                "https://cdn.example.invalid/a.png".into()
            ))
        );
    }

    #[test]
    fn a_bridged_picture_the_server_relays_reads_through_its_own_route() {
        let webhook = Uuid::from_u128(11);
        let user = Uuid::from_u128(12);
        assert_eq!(
            AvatarOwner::bridged(&format!("/webhooks/{webhook}/avatar")),
            Some(AvatarOwner::Webhook(webhook))
        );
        assert_eq!(
            AvatarOwner::bridged(&format!("/users/{user}/avatar")),
            Some(AvatarOwner::User(user))
        );
        assert_eq!(AvatarOwner::bridged("/emojis/x/image"), None);
        assert_eq!(
            AvatarOwner::bridged("http://plain.example.invalid/a.png"),
            None
        );
    }

    #[test]
    fn an_announced_avatar_names_whose_it_is_and_nothing_else_does() {
        let id = Uuid::from_u128(5);
        assert_eq!(
            AvatarOwner::of_source(&MediaSource::UserAvatar { user: id }),
            Some(AvatarOwner::User(id))
        );
        assert_eq!(
            AvatarOwner::of_source(&MediaSource::WebhookAvatar { webhook: id }),
            Some(AvatarOwner::Webhook(id))
        );
        assert_eq!(AvatarOwner::of_source(&MediaSource::ServerIcon), None);
    }
}
