//! Inbox preview facts reuse shared authorship and snippet reduction; no history or read is invented.

use crate::{
    error::FfiError,
    message::{FfiAuthorIdentity, FfiAvatarOwner, FfiMessage},
    message_presentation::FfiSnippet,
    notification_error::FfiNotificationError,
    notification_records::FfiNotificationRecord,
    notifications::FfiNotifications,
};
use papo_sdk_ui as ui;
use std::sync::Arc;

/// Detached inbox display facts; holding them grants neither channel nor media access.
#[derive(Clone, uniffi::Record)]
pub struct FfiInboxPresentation {
    /// The shared person/external/webhook authorship rule applied to the original inbox fields.
    pub author: FfiAuthorIdentity,
    /// Original shared avatar identity; image reads still need the source account capability.
    pub avatar: Option<FfiAvatarOwner>,
    /// Shared privacy-aware snippet. Concealed content is never returned as display text.
    pub snippet: FfiSnippet,
}

fn presentation(record: &ui::sdk::NotificationRecord) -> FfiInboxPresentation {
    let row = record.record.as_ref();
    let message = ui::sdk::Message {
        id: row.message_id.clone(),
        channel_id: row.channel_id.clone(),
        author_id: row.author_id.clone(),
        webhook_id: row.webhook_id.clone(),
        external_author: row.external_author.clone(),
        content: row.message_content.clone(),
        ..ui::sdk::Message::default()
    };
    let content = ui::message_content::MessageContent::parse(
        row.message_content.as_deref().unwrap_or_default(),
    );
    let fields = FfiMessage::from(&message).snapshot();
    FfiInboxPresentation {
        author: fields.author,
        avatar: fields.avatar,
        snippet: ui::snippet(&message, &content).into(),
    }
}

#[uniffi::export]
impl FfiNotifications {
    /// Presents one original fetched row without requiring its channel to remain navigable.
    /// Explicit inbox read acknowledgment remains possible for an inaccessible conversation.
    ///
    /// # Errors
    /// Rejects released/revoked owners, foreign accounts and records from a replaced connection.
    pub fn inbox_presentation(
        &self,
        record: &Arc<FfiNotificationRecord>,
    ) -> Result<FfiInboxPresentation, FfiNotificationError> {
        let session = self.original_session()?;
        if record.inner.account != session.account() {
            return Err(FfiNotificationError::InvalidData);
        }
        if record.inner.generation != session.generation() {
            return Err(FfiNotificationError::Session {
                reason: FfiError::Superseded,
            });
        }
        let value = presentation(&record.inner);
        if session.is_closed() {
            return Err(FfiNotificationError::Session {
                reason: FfiError::Closed,
            });
        }
        if record.inner.generation != session.generation() {
            return Err(FfiNotificationError::Session {
                reason: FfiError::Superseded,
            });
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    //! Synthetic inbox fields exercise the same shared reducer used by ordinary message snippets.

    use super::*;
    use crate::message_presentation::FfiSnippetPart;

    #[test]
    fn inbox_preview_keeps_external_authorship_and_conceals_spoiler_text() {
        let account = ui::sdk::AccountId::new(
            ui::sdk::ServerAddress::parse("https://preview.example.invalid")
                .unwrap()
                .id(),
            ui::sdk::Uuid::from_u128(1),
        );
        let record = ui::sdk::NotificationRecord {
            account,
            generation: ui::sdk::Generation::for_test(1),
            record: Arc::new(
                serde_json::from_value(serde_json::json!({
                    "author_id": ui::sdk::Uuid::from_u128(2).to_string(),
                    "webhook_id": ui::sdk::Uuid::from_u128(3).to_string(),
                    "external_author": {"name": "Guest", "id": "external"},
                    "message_content": "Visible ||concealed||",
                }))
                .unwrap(),
            ),
            actual_mention: false,
        };
        let facts = presentation(&record);
        assert!(matches!(facts.author, FfiAuthorIdentity::External { .. }));
        let FfiSnippet::Text { parts } = facts.snippet else {
            panic!("text snippet expected");
        };
        assert!(
            parts
                .iter()
                .any(|part| matches!(part, FfiSnippetPart::Spoiler))
        );
        assert!(parts.iter().all(|part| match part {
            FfiSnippetPart::Text { text } => !text.contains("concealed"),
            _ => true,
        }));
    }
}
