//! Lightweight owned-GIF candidates from message metadata; SDK acquisition validates actual bytes and authority.

use papo_sdk::{Attachment, Embed, Message, OwnedGifSource, Uuid};

#[cfg(test)]
mod tests;

/// A possible owned favorite; this metadata alone grants neither byte access nor durable ownership.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedGifCandidate {
    /// Exact backend representation to acquire through the account expression service.
    pub source: OwnedGifSource,
    /// Original filename or embed title, bounded to the expression title limit.
    pub title: String,
}

/// Candidate attachment originals and relayed GIF images in original message order.
/// Provider GIPHY links keep their existing provider-favorite path.
#[must_use]
pub fn owned_gif_candidates(message: &Message) -> Vec<OwnedGifCandidate> {
    message
        .attachments
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter_map(attachment)
        .chain(
            message
                .embeds
                .as_deref()
                .unwrap_or_default()
                .iter()
                .filter_map(embed),
        )
        .collect()
}

fn title(value: Option<&str>) -> String {
    let value = value.unwrap_or_default();
    let mut end = value.len().min(4096);
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].to_owned()
}

fn gif_mime(value: Option<&str>) -> bool {
    value
        .and_then(|mime| mime.split(';').next())
        .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("image/gif"))
}

fn attachment(value: &Attachment) -> Option<OwnedGifCandidate> {
    if !gif_mime(value.mime_type.as_deref())
        && !value
            .original_file_name
            .as_deref()
            .is_some_and(|name| name.to_ascii_lowercase().ends_with(".gif"))
    {
        return None;
    }
    if value
        .size_bytes
        .and_then(|size| u64::try_from(size).ok())
        .is_some_and(|size| size > papo_sdk::MAX_ATTACHMENT_BYTES)
    {
        return None;
    }
    Some(OwnedGifCandidate {
        source: OwnedGifSource::Attachment(Uuid::parse_str(value.id.as_deref()?).ok()?),
        title: title(value.original_file_name.as_deref()),
    })
}

fn embed(value: &Embed) -> Option<OwnedGifCandidate> {
    if crate::favorite_gif_of(value).is_some() {
        return None;
    }
    let picture = value
        .thumbnail
        .as_ref()
        .filter(|picture| picture.mime_type.is_some())
        .or(value.image.as_ref())?;
    if value.fetch_method.as_deref() != Some("gif") && !gif_mime(picture.mime_type.as_deref()) {
        return None;
    }
    let revision = value.fetched_at.as_ref().or(value.created_at.as_ref())?;
    if revision.is_empty() || revision.len() > 256 {
        return None;
    }
    Some(OwnedGifCandidate {
        source: OwnedGifSource::EmbedImage {
            embed: Uuid::parse_str(value.id.as_deref()?).ok()?,
            revision: revision.clone(),
        },
        title: title(value.title.as_deref()),
    })
}
