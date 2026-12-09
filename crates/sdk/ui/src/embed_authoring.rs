//! Faithful custom-embed replacement inputs from one received message revision.
//! Backend validation and mutation stay authoritative; this helper never fetches media.

use papo_sdk::{
    Embed, EmbedField, EmbedInput, EmbedInputAuthor, EmbedInputFieldsItem, EmbedInputFooter,
    EmbedMedia, EmbedMediaInput, Message,
};

mod refusal;
pub use refusal::{EmbedEditComponent, EmbedEditError, EmbedEditField, EmbedEditMedia};

/// Maximum Unicode scalar count accepted for a direct custom-video input URL by the pin.
const MAX_VIDEO_URL_CHARS: usize = 2048;

/// Derives the complete custom-embed replacement list from this message revision.
///
/// Custom embeds retain their received list order. Fields use the shared card order:
/// ascending `position`, with unpositioned fields last and ties in received order.
/// Optional authored values stay optional, including absent versus empty field lists.
/// Known `link` embeds belong to the backend crawler and are deliberately excluded;
/// replacing custom embeds does not replace crawler-owned embeds.
///
/// The result is an explicit replacement candidate, not an edit permission or a promise
/// that the backend will accept it. Pass `Some(inputs)` to an ordinary edit to replace
/// custom embeds; `Some(Vec::new())` clears them. Pass `None` for a text-only edit that
/// retains the original custom embeds, including their protected media and IDs.
///
/// # Errors
/// Refuses the entire derivation when any received embed cannot be represented faithfully.
/// No partial list is returned: applying one would delete the omitted custom embeds.
/// Protected image/thumbnail/author/footer media cannot be recreated from public input.
/// Only a direct custom video's retained HTTPS URL and supported MIME can be reused.
/// Refusal never prevents a text-only edit with `embeds: None`.
pub fn editable_custom_embeds(message: &Message) -> Result<Vec<EmbedInput>, EmbedEditError> {
    message
        .embeds
        .iter()
        .flatten()
        .enumerate()
        .filter_map(|(embed_index, embed)| match embed.source_type.as_deref() {
            Some("link") => None,
            Some("custom") => Some(editable(embed, embed_index)),
            _ => Some(Err(EmbedEditError::UnrecognizedSource { embed_index })),
        })
        .collect()
}

fn editable(embed: &Embed, embed_index: usize) -> Result<EmbedInput, EmbedEditError> {
    let protected = [
        (embed.thumbnail.is_some(), EmbedEditMedia::Thumbnail),
        (embed.image.is_some(), EmbedEditMedia::Image),
        (
            embed
                .author
                .as_ref()
                .is_some_and(|author| author.media.is_some()),
            EmbedEditMedia::AuthorIcon,
        ),
        (
            embed
                .footer
                .as_ref()
                .is_some_and(|footer| footer.icon.is_some()),
            EmbedEditMedia::FooterIcon,
        ),
    ];
    if let Some((_, media)) = protected.into_iter().find(|(present, _)| *present) {
        return Err(EmbedEditError::ProtectedMedia { embed_index, media });
    }
    // These presentation components have no custom input counterpart. Ignoring them would
    // make an apparently successful replacement lose a component from this revision.
    let unsupported = [
        (embed.provider.is_some(), EmbedEditComponent::Provider),
        (embed.embed_url.is_some(), EmbedEditComponent::PlayerUrl),
    ];
    if let Some((_, component)) = unsupported.into_iter().find(|(present, _)| *present) {
        return Err(EmbedEditError::UnsupportedComponent {
            embed_index,
            component,
        });
    }
    Ok(EmbedInput {
        title: embed.title.clone(),
        description: embed.description.clone(),
        url: embed.url.clone(),
        color: embed.color.clone(),
        site_name: embed.site_name.clone(),
        author: embed.author.as_ref().map(|author| EmbedInputAuthor {
            name: author.name.clone(),
            url: author.url.clone(),
            icon_url: None,
        }),
        footer: embed.footer.as_ref().map(|footer| EmbedInputFooter {
            text: footer.text.clone(),
        }),
        thumbnail: None,
        image: None,
        video: embed
            .video
            .as_ref()
            .map(|media| video(media, embed_index))
            .transpose()?,
        fields: embed
            .fields
            .as_deref()
            .map(|fields| ordered_fields(fields, embed_index))
            .transpose()?,
    })
}

fn video(media: &EmbedMedia, embed_index: usize) -> Result<EmbedMediaInput, EmbedEditError> {
    let Some(raw) = media.url.as_deref() else {
        return Err(EmbedEditError::UnsupportedVideo { embed_index });
    };
    let supported_mime = matches!(
        media.mime_type.as_deref(),
        Some("video/mp4" | "video/webm" | "video/ogg")
    );
    let public_source = raw.chars().count() <= MAX_VIDEO_URL_CHARS
        && url::Url::parse(raw).is_ok_and(|url| {
            url.scheme() == "https"
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
                && url.port().is_none()
        });
    if !supported_mime || !public_source {
        return Err(EmbedEditError::UnsupportedVideo { embed_index });
    }
    // The pinned backend retains a custom video's public URL/MIME. Pictures instead lose
    // their original URLs when relayed, and are refused before reaching this conversion.
    Ok(EmbedMediaInput {
        url: media.url.clone(),
        mime_type: media.mime_type.clone(),
        attachment_name: None,
    })
}

fn ordered_fields(
    fields: &[EmbedField],
    embed_index: usize,
) -> Result<Vec<EmbedInputFieldsItem>, EmbedEditError> {
    let mut ordered: Vec<_> = fields.iter().enumerate().collect();
    ordered.sort_by_key(|(_, field)| field.position.unwrap_or(i64::MAX));
    ordered
        .into_iter()
        .map(|(field_index, field)| {
            let required = |value: Option<&String>, component| {
                value.cloned().ok_or(EmbedEditError::MissingFieldText {
                    embed_index,
                    field_index,
                    field: component,
                })
            };
            Ok(EmbedInputFieldsItem {
                name: required(field.name.as_ref(), EmbedEditField::Name)?,
                value: required(field.value.as_ref(), EmbedEditField::Value)?,
                inline: field.inline,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
