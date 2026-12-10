//! Coherent direct-media and filtered-content transfer; all admission policy stays in SDK UI.
use crate::{
    content::FfiContent, media_source::FfiMediaSource, message::FfiMessage,
    presentation_media::FfiAttachmentKind,
};
use std::sync::Arc;

/// One shared admitted passive media source.
#[derive(Clone, uniffi::Record)]
pub struct FfiDirectMedia {
    /// Exact original account-scoped SDK source.
    pub source: FfiMediaSource,
    /// Shared media classification.
    pub kind: FfiAttachmentKind,
    /// Authored accessible label.
    pub label: String,
}
/// Filtered drawing content and the sources that justify every removed address.
#[derive(Clone, uniffi::Record)]
pub struct FfiDirectMediaProjection {
    /// Shared drawing tree; original message content remains available for Copy.
    pub content: Arc<FfiContent>,
    /// Admitted sources in authored order, bounded with backend previews.
    pub media: Vec<FfiDirectMedia>,
}
#[uniffi::export]
impl FfiMessage {
    /// Passive media admission over the original shared parser tree. Native callers never
    /// reparse URLs, classify providers or filter text separately from this result.
    #[must_use]
    pub fn direct_media(&self, content: &Arc<FfiContent>) -> FfiDirectMediaProjection {
        let projection = papo_sdk_ui::direct_media(&self.inner, &content.inner);
        FfiDirectMediaProjection {
            content: FfiContent::from_arc(Arc::new(projection.content)),
            media: projection
                .media
                .into_iter()
                .map(|item| FfiDirectMedia {
                    source: item.source.into(),
                    kind: item.kind.into(),
                    label: item.label,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transfer_keeps_filtered_content_paired_with_sources_and_original_copy_text() {
        let source = "caption https://cdn.example/a.gif?token=A%2FB";
        let message = FfiMessage::from_arc(Arc::new(papo_sdk_ui::sdk::Message {
            content: Some(source.into()),
            ..Default::default()
        }));
        let content = FfiContent::from_arc(Arc::new(
            papo_sdk_ui::message_content::MessageContent::parse(source),
        ));
        let projected = message.direct_media(&content);
        assert_eq!(projected.media.len(), 1);
        assert_eq!(
            projected.media[0].source,
            FfiMediaSource::External {
                url: "https://cdn.example/a.gif?token=A%2FB".into()
            }
        );
        assert!(
            matches!(projected.content.blocks().as_slice(), [crate::content::FfiBlock::Paragraph { inlines }] if matches!(inlines.as_slice(), [crate::content::FfiInline::Text { text, .. }] if text == "caption"))
        );
        assert_eq!(message.snapshot().content.as_deref(), Some(source));
    }
}
