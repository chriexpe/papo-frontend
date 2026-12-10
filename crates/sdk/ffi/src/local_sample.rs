//! Distinct offline sample inputs and rows; this translation creates no live session or window evidence.

use std::sync::Arc;

use papo_sdk_ui::{self as ui, sdk};

use crate::{
    content::FfiContent,
    embed_fields::FfiEmbed,
    error::FfiError,
    identity::parse_uuid,
    local_sample_fields::{FfiLocalSampleAttachment, sample_embed},
    message::FfiMessage,
    message_fields::FfiExternalAuthor,
    timeline_records::FfiReplyOriginal,
};

/// A reply explicitly supplied by a bundled local script, never a live history claim.
#[derive(Clone, uniffi::Enum)]
pub enum FfiLocalSampleReply {
    /// No reply.
    None,
    /// A preceding local line, identified by its sample UUID.
    To {
        /// Stable local sample UUID.
        id: String,
    },
    /// The script depicts a deleted original.
    Deleted,
}

/// Typed native script data. It is used only by the offline sample renderer.
#[derive(Clone, uniffi::Record)]
pub struct FfiLocalSampleLine {
    /// Stable local sample UUID.
    pub id: String,
    /// Stable local channel UUID; no account has this channel.
    pub channel_id: String,
    /// Local person's UUID, when the script has a person author.
    pub author_id: Option<String>,
    /// Local external-author display data.
    pub external_author: Option<FfiExternalAuthor>,
    /// Native sample text, parsed by the ordinary shared content parser.
    pub content: String,
    /// Exact RFC3339 sample timestamp supplied by the native clock.
    pub created_at: String,
    /// Native civil day as signed days since 1970-01-01.
    pub day: i64,
    /// Explicit local reply reference.
    pub reply: FfiLocalSampleReply,
    /// Local media metadata. Byte resolution remains the native bundled-asset map.
    pub attachments: Vec<FfiLocalSampleAttachment>,
    /// Local card metadata, passed through the ordinary shared card projection.
    pub embeds: Vec<FfiEmbed>,
}

/// Read-only local presentation. These rows carry no timeline stamp, source or operation capability.
#[derive(Clone, uniffi::Enum)]
pub enum FfiLocalSampleItem {
    /// Local sample message with ordinary shared parsing and local-only reply resolution.
    Message {
        /// Stable sample UUID.
        id: String,
        /// Immutable sample payload; it is not an authenticated message admission.
        message: Arc<FfiMessage>,
        /// Shared parse of that exact sample body.
        content: Arc<FfiContent>,
        /// Original held by the local script, when available.
        reply: Option<FfiReplyOriginal>,
    },
    /// Native civil date boundary.
    Date {
        /// Signed civil days since 1970-01-01.
        day: i64,
        /// Sample UUID following this separator.
        before_message_id: String,
    },
    /// Future sample row kind, without invented live authority.
    Unsupported,
}

/// Builds the existing Desktop sample projection from explicit native script data.
/// It performs no client lookup, storage, network work, reading or mutation.
///
/// # Errors
/// Returns `InvalidInput` for malformed sample UUIDs or timestamps.
#[uniffi::export]
pub fn local_sample_rows(
    lines: Vec<FfiLocalSampleLine>,
) -> Result<Vec<FfiLocalSampleItem>, FfiError> {
    let script = lines
        .into_iter()
        .map(sample_line)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ui::local_sample_items(script)
        .iter()
        .map(|item| match item.as_ref() {
            ui::TimelineItem::Message {
                id,
                message,
                content,
                reply,
                ..
            } => FfiLocalSampleItem::Message {
                id: id.to_string(),
                message: FfiMessage::from_arc(Arc::clone(message)),
                content: FfiContent::from_arc(Arc::clone(content)),
                reply: reply.clone().map(Into::into),
            },
            ui::TimelineItem::DateSeparator { day, before } => FfiLocalSampleItem::Date {
                day: *day,
                before_message_id: before.to_string(),
            },
            _ => FfiLocalSampleItem::Unsupported,
        })
        .collect())
}

fn sample_line(line: FfiLocalSampleLine) -> Result<ui::LocalSampleLine, FfiError> {
    let id = parse_uuid(&line.id)?;
    parse_uuid(&line.channel_id)?;
    if let Some(author) = &line.author_id {
        parse_uuid(author)?;
    }
    chrono::DateTime::parse_from_rfc3339(&line.created_at).map_err(|_| FfiError::InvalidInput)?;
    let (reply, reply_to) = match line.reply {
        FfiLocalSampleReply::None => (ui::LocalSampleReply::None, None),
        FfiLocalSampleReply::Deleted => (ui::LocalSampleReply::Deleted, None),
        FfiLocalSampleReply::To { id } => (ui::LocalSampleReply::To(parse_uuid(&id)?), Some(id)),
    };
    Ok(ui::LocalSampleLine {
        id,
        day: line.day,
        reply,
        message: Arc::new(sdk::Message {
            id: Some(line.id),
            channel_id: Some(line.channel_id),
            author_id: line.author_id,
            external_author: line.external_author.map(Into::into),
            content: Some(line.content),
            created_at: Some(line.created_at),
            reply_to,
            attachments: Some(line.attachments.into_iter().map(Into::into).collect()),
            embeds: Some(line.embeds.into_iter().map(sample_embed).collect()),
            ..sdk::Message::default()
        }),
    })
}

#[cfg(test)]
mod tests {
    //! The sample boundary stays local and rejects malformed script identities before projection.

    use super::*;

    fn line() -> FfiLocalSampleLine {
        FfiLocalSampleLine {
            id: sdk::Uuid::from_u128(1).to_string(),
            channel_id: sdk::Uuid::from_u128(2).to_string(),
            author_id: None,
            external_author: None,
            content: String::new(),
            created_at: "1970-01-01T00:00:00Z".into(),
            day: 0,
            reply: FfiLocalSampleReply::None,
            attachments: Vec::new(),
            embeds: Vec::new(),
        }
    }

    #[test]
    fn local_rows_need_no_client_and_keep_the_native_date() -> Result<(), FfiError> {
        let rows = local_sample_rows(vec![line()])?;
        assert!(matches!(rows[0], FfiLocalSampleItem::Date { day: 0, .. }));
        assert!(matches!(
            rows[1],
            FfiLocalSampleItem::Message { reply: None, .. }
        ));
        Ok(())
    }

    #[test]
    fn invalid_local_identity_is_a_typed_refusal() {
        let mut invalid = line();
        invalid.id = "not-a-sample-uuid".into();
        assert!(matches!(
            local_sample_rows(vec![invalid]),
            Err(FfiError::InvalidInput)
        ));
    }
}
