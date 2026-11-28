//! What a notification says, as facts: who sent the message, where it was sent, which
//! server, and the one-line summary of its content when the preview policy gave it. The
//! words around them ("{author} · #{channel}", "New message"), the server suffix rule and
//! the mentions' names are the client's; which messages notify is `papo-sdk`'s policy.

use papo_sdk::{Message, NotificationDelivery, ResourceSnapshot};

use crate::{
    AuthorIdentity, display_name,
    message_content::MessageContent,
    message_snippet::{Snippet, snippet},
};

/// The facts a notification's title and body are made from.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct NotificationText {
    /// The sender's name: a person's nickname else username, a bridged or webhook
    /// identity's own name. None when the account's resources don't name them.
    pub sender: Option<String>,
    /// Where the message was sent.
    pub place: NotificationPlace,
    /// The server's name, when its resources have one.
    pub server: Option<String>,
    /// The message summed up in one line (`message_snippet`). None when the preview policy
    /// kept the content out: the client then says only that a message came.
    pub body: Option<Snippet>,
}

/// Where a notified message was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NotificationPlace {
    /// A direct conversation.
    Direct,
    /// A server channel, by name; None when the resources hold no name for it.
    Channel(Option<String>),
}

/// The facts of `delivery`, named from `resources`, the delivering account's resources.
#[must_use]
pub fn notification_text(
    delivery: &NotificationDelivery,
    resources: &ResourceSnapshot,
) -> NotificationText {
    let message = message_of(delivery);
    let sender = match AuthorIdentity::for_message(&message) {
        AuthorIdentity::Person(user) => resources
            .users
            .get(user)
            .and_then(|user| display_name(user.nickname.as_deref(), user.username.as_deref()))
            .map(str::to_owned),
        AuthorIdentity::External(author) => author.name.filter(|name| !name.is_empty()),
        _ => None,
    };
    let place = if delivery.direct {
        NotificationPlace::Direct
    } else {
        NotificationPlace::Channel(
            resources
                .channels
                .get(delivery.target.channel)
                .and_then(|channel| channel.name.clone()),
        )
    };
    let body = delivery.preview.as_ref().map(|preview| {
        let content = MessageContent::parse(&preview.content);
        snippet(&message, &content)
    });
    NotificationText {
        sender,
        place,
        server: resources
            .server
            .as_ref()
            .and_then(|server| server.name.clone()),
        body,
    }
}

/// The message as far as `delivery` tells it: always its sender, and its content and files
/// only with a preview, so a snippet never draws on what policy held back.
fn message_of(delivery: &NotificationDelivery) -> Message {
    let preview = delivery.preview.as_ref();
    Message {
        id: Some(delivery.target.message.to_string()),
        channel_id: Some(delivery.target.channel.to_string()),
        author_id: delivery.sender.author.map(|author| author.to_string()),
        webhook_id: delivery.sender.webhook.map(|webhook| webhook.to_string()),
        external_author: delivery.sender.external.clone(),
        content: preview.map(|preview| preview.content.clone()),
        attachments: preview.map(|preview| preview.attachments.clone()),
        ..Message::default()
    }
}

#[cfg(test)]
mod tests {
    //! Notification facts from synthetic deliveries and resources.

    use papo_sdk::{
        AccountId, Generation, NotificationPreview, NotificationSender, NotificationTarget,
        ServerAddress, Uuid,
    };

    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(0x4000 + n)
    }

    fn delivery(preview: Option<NotificationPreview>) -> NotificationDelivery {
        let server = ServerAddress::parse("https://lumen.example.invalid")
            .unwrap()
            .id();
        NotificationDelivery {
            target: NotificationTarget {
                account: AccountId::new(server, id(0)),
                generation: Generation::for_test(1),
                channel: id(2),
                message: id(3),
            },
            sender: NotificationSender {
                author: Some(id(4)),
                ..NotificationSender::default()
            },
            at: None,
            direct: false,
            preview,
            sound: true,
        }
    }

    fn resources() -> ResourceSnapshot {
        let channel = papo_sdk::Channel {
            id: Some(id(2).to_string()),
            r#type: Some("text".into()),
            name: Some("geral".into()),
            permissions: Some(vec![]),
            ..papo_sdk::Channel::default()
        };
        let person = |n: u128, username: &str, nickname: &str| papo_sdk::UserSummary {
            id: Some(id(n).to_string()),
            username: Some(username.into()),
            nickname: nickname.into(),
            roles: Some(vec![]),
            ..papo_sdk::UserSummary::default()
        };
        let mut snapshot = ResourceSnapshot::fixture(
            Generation::for_test(1),
            None,
            vec![channel],
            vec![],
            vec![person(0, "me", ""), person(4, "lia", "Lia")],
            vec![],
            vec![],
            vec![],
            id(0),
        )
        .unwrap();
        snapshot.server = Some(std::sync::Arc::new(papo_sdk::ServerRecord {
            id: id(9),
            name: Some("Lumen".into()),
            icon_format: None,
            owner_id: None,
            public: None,
            owner_username: None,
            created_at: None,
            channel_count: None,
            member_count: None,
            role_count: None,
        }));
        snapshot
    }

    fn preview(content: &str, attachments: Vec<papo_sdk::Attachment>) -> NotificationPreview {
        NotificationPreview {
            content: content.to_owned(),
            attachments,
        }
    }

    #[test]
    fn names_the_sender_channel_and_server_without_a_preview() {
        let text = notification_text(&delivery(None), &resources());
        assert_eq!(text.sender.as_deref(), Some("Lia"));
        assert_eq!(
            text.place,
            NotificationPlace::Channel(Some("geral".to_owned()))
        );
        assert_eq!(text.server.as_deref(), Some("Lumen"));
        assert_eq!(text.body, None);
    }

    #[test]
    fn a_direct_message_names_no_channel() {
        let mut direct = delivery(None);
        direct.direct = true;
        assert_eq!(
            notification_text(&direct, &resources()).place,
            NotificationPlace::Direct
        );
    }

    #[test]
    fn the_body_is_the_reply_snippet() {
        let text = notification_text(
            &delivery(Some(preview("oi **todos**", vec![]))),
            &resources(),
        );
        assert!(matches!(text.body, Some(Snippet::Text(_))));
        let image = papo_sdk::Attachment {
            mime_type: Some("image/png".to_owned()),
            original_file_name: Some("a.png".to_owned()),
            ..papo_sdk::Attachment::default()
        };
        let media = notification_text(&delivery(Some(preview("", vec![image]))), &resources());
        assert_eq!(media.body, Some(Snippet::Image));
    }

    #[test]
    fn a_bridged_identity_wins_and_an_unknown_person_is_unnamed() {
        let mut bridged = delivery(None);
        bridged.sender.external = Some(papo_sdk::ExternalAuthor {
            name: Some("Bot".to_owned()),
            ..papo_sdk::ExternalAuthor::default()
        });
        assert_eq!(
            notification_text(&bridged, &resources()).sender.as_deref(),
            Some("Bot")
        );
        let mut stranger = delivery(None);
        stranger.sender.author = Some(id(7));
        assert_eq!(notification_text(&stranger, &resources()).sender, None);
    }
}
