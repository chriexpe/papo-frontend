//! Account-relative avatar routes for timeline authors. Clients own decoded pictures and fallbacks.

use papo_sdk::{MediaSource, Message, Uuid};

/// Whose picture an avatar shows.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AvatarOwner {
    /// A person: their profile photo.
    User(Uuid),
    /// A webhook posting under its own name: its picture.
    Webhook(Uuid),
}

impl AvatarOwner {
    /// Where the SDK reads the picture from.
    #[must_use]
    pub fn source(&self) -> MediaSource {
        match self {
            AvatarOwner::User(user) => MediaSource::UserAvatar { user: *user },
            AvatarOwner::Webhook(webhook) => MediaSource::WebhookAvatar { webhook: *webhook },
        }
    }

    /// Whose picture `source` is, for a picture that changes under one key.
    #[must_use]
    pub fn of_source(source: &MediaSource) -> Option<AvatarOwner> {
        match source {
            MediaSource::UserAvatar { user } => Some(AvatarOwner::User(*user)),
            MediaSource::WebhookAvatar { webhook } => Some(AvatarOwner::Webhook(*webhook)),
            _ => None,
        }
    }

    /// Whose picture `message`'s avatar shows: a bridged author's own (none when the bridge
    /// names none), else the webhook's that posted it, else its author's.
    #[must_use]
    pub fn of_message(message: &Message) -> Option<AvatarOwner> {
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
    /// anything else leaves the avatar without a photo.
    fn bridged(address: &str) -> Option<AvatarOwner> {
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
    fn an_external_picture_never_contacts_the_origin_or_uses_the_bridge_account() {
        let bridged = Message {
            external_author: Some(papo_sdk::ExternalAuthor {
                avatar_url: Some("https://cdn.example.invalid/a.png".into()),
                ..Default::default()
            }),
            webhook_id: Some(Uuid::from_u128(9).to_string()),
            ..message(7)
        };
        assert_eq!(AvatarOwner::of_message(&bridged), None);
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
