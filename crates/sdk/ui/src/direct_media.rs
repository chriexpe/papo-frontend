//! Passive direct-media admission over shared parser provenance, paired with its text projection.
//! Named links, code and spoilers never initiate a media request. Native code draws these exact
//! sources through the SDK; it does not parse addresses or hide text independently.

use papo_sdk::{MediaSource, Message};
use url::Url;

use crate::message_content::{Block, Inline, LinkOrigin, MessageContent};
use crate::{AttachmentKind, LinkPreview, MAX_PREVIEWS, link_previews};

/// An admitted anonymous source with its semantic kind and authored accessible label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectMedia {
    /// Original address spelling, retained even for signed queries.
    pub source: MediaSource,
    /// Shared extension/query classification; the decoder still validates received bytes.
    pub kind: AttachmentKind,
    /// Authored image label, otherwise the literal address.
    pub label: String,
}

/// One coherent projection: only a source present here may disappear from `content`.
#[derive(Clone, Debug, PartialEq)]
pub struct DirectMediaProjection {
    /// Presentation tree; the original message and content are never modified.
    pub content: MessageContent,
    /// Admitted direct sources, after backend previews reserve their slots.
    pub media: Vec<DirectMedia>,
}

/// Admit visible bare HTTPS media and explicit Markdown images under the shared preview cap.
#[must_use]
pub fn direct_media(message: &Message, content: &MessageContent) -> DirectMediaProjection {
    let previews = link_previews(message);
    let mut projection = DirectMediaProjection {
        content: content.clone(),
        media: Vec::new(),
    };
    project_blocks(
        &mut projection.content.blocks,
        &previews,
        &mut projection.media,
    );
    projection
}

fn project_blocks(blocks: &mut Vec<Block>, previews: &[LinkPreview], media: &mut Vec<DirectMedia>) {
    for block in &mut *blocks {
        match block {
            Block::Paragraph(inlines) | Block::Heading { inlines, .. } => {
                project_inlines(inlines, previews, media);
            }
            Block::BlockQuote(inner) => project_blocks(inner, previews, media),
            Block::List { items, .. } => {
                for item in items {
                    project_blocks(&mut item.blocks, previews, media);
                }
            }
            Block::Table { header, rows, .. } => {
                for cell in header.iter_mut().chain(rows.iter_mut().flatten()) {
                    project_inlines(cell, previews, media);
                }
            }
            _ => {}
        }
    }
    blocks.retain(|block| !matches!(block, Block::Paragraph(inlines) if inlines.is_empty()));
}

fn project_inlines(
    inlines: &mut Vec<Inline>,
    previews: &[LinkPreview],
    media: &mut Vec<DirectMedia>,
) {
    let mut hid = false;
    inlines.retain_mut(|inline| {
        let Inline::Text {
            text,
            link: Some(address),
            origin,
            ..
        } = inline
        else {
            return true;
        };
        if !matches!(origin, LinkOrigin::Bare | LinkOrigin::Image) {
            return true;
        }
        let relayed = previews
            .iter()
            .find(|preview| preview.page().is_some_and(|page| page.address == *address));
        let admitted = if let Some(preview) = relayed {
            // Cards keep their text. Bare pictures already have an admitted SDK relay.
            matches!(preview, LinkPreview::Media(_))
        } else {
            let source = MediaSource::External(address.clone());
            if media.iter().any(|item| item.source == source) {
                true
            } else if previews.len() + media.len() < MAX_PREVIEWS {
                if let Some(kind) = direct_kind(address, *origin == LinkOrigin::Image) {
                    media.push(DirectMedia {
                        source,
                        kind,
                        label: text.clone(),
                    });
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        if !admitted {
            return true;
        }
        hid = true;
        if *origin == LinkOrigin::Image && text != address {
            // A descriptive Markdown image caption remains visible and selectable.
            if let Inline::Text { link, origin, .. } = inline {
                *link = None;
                *origin = LinkOrigin::None;
            }
            true
        } else {
            false
        }
    });
    if hid {
        while inlines.first().is_some_and(empty_edge) {
            inlines.remove(0);
        }
        while inlines.last().is_some_and(empty_edge) {
            inlines.pop();
        }
        if let Some(Inline::Text { text, .. }) = inlines.first_mut() {
            *text = text.trim_start().to_owned();
        }
        if let Some(Inline::Text { text, .. }) = inlines.last_mut() {
            *text = text.trim_end().to_owned();
        }
    }
}

fn empty_edge(inline: &Inline) -> bool {
    matches!(inline, Inline::LineBreak)
        || matches!(inline, Inline::Text { text, .. } if text.trim().is_empty())
}

fn direct_kind(address: &str, image: bool) -> Option<AttachmentKind> {
    let url = Url::parse(address).ok()?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let name = url.path_segments()?.next_back().unwrap_or_default();
    let format = url
        .query_pairs()
        .find(|(key, _)| key == "format" || key == "fm")
        .map(|(_, value)| value.into_owned());
    let extension = format
        .as_deref()
        .or_else(|| name.rsplit_once('.').map(|(_, extension)| extension))
        .unwrap_or_default()
        .to_ascii_lowercase();
    let kind = match extension.as_str() {
        "gif" => AttachmentKind::Gif,
        "jpg" | "jpeg" | "png" | "webp" => AttachmentKind::Image,
        "" if image => AttachmentKind::Image,
        _ => AttachmentKind::from_file("", Some(name), None),
    };
    (!matches!(kind, AttachmentKind::File)).then_some(kind)
}

#[cfg(test)]
mod tests;
