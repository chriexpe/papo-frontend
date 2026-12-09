//! Typed translation of safe authoring preparation from an original SDK message revision.
//! The shared UI helper owns fidelity; SDK admission and the backend own permission and mutation.

use papo_sdk_ui as ui;

use crate::{message::FfiMessage, outgoing_embed::FfiEmbedInput};

/// Protected media that cannot be recreated from the received presentation record.
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiEmbedEditMedia {
    /// Relayed thumbnail, including an uploaded attachment used by the embed.
    Thumbnail,
    /// Relayed main image.
    Image,
    /// Relayed author icon.
    AuthorIcon,
    /// Footer icon without an authored input counterpart.
    FooterIcon,
    /// A newer shared protected component unknown to this binding version.
    Unsupported,
}

/// A received custom component that the current authoring input cannot preserve.
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiEmbedEditComponent {
    /// Provider identity.
    Provider,
    /// Provider-player address.
    PlayerUrl,
    /// A newer unsupported component unknown to this binding version.
    Unsupported,
}

/// Required field text absent from the received record.
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiEmbedEditField {
    /// Field name.
    Name,
    /// Field value.
    Value,
    /// A newer required field unknown to this binding version.
    Unsupported,
}

/// All-or-nothing refusal to derive a custom-embed replacement; text-only editing remains valid.
/// Indices refer to zero-based positions in the original received arrays, before field ordering.
#[derive(Clone, Debug, thiserror::Error, uniffi::Error)]
pub enum FfiEmbedEditError {
    /// Missing or unknown source type prevents safe classification of this embed.
    #[error("received embed source is not recognized")]
    UnrecognizedSource {
        /// Original message embed-array index.
        embed_index: u64,
    },
    /// A received media component lacks its reusable original public input.
    #[error("received embed contains protected media")]
    ProtectedMedia {
        /// Original message embed-array index.
        embed_index: u64,
        /// Protected media component.
        media: FfiEmbedEditMedia,
    },
    /// A component has no faithful authored replacement representation.
    #[error("received embed component cannot be represented")]
    UnsupportedComponent {
        /// Original message embed-array index.
        embed_index: u64,
        /// Unsupported received component.
        component: FfiEmbedEditComponent,
    },
    /// A video lacks its supported public HTTPS source or MIME.
    #[error("received embed video cannot be represented")]
    UnsupportedVideo {
        /// Original message embed-array index.
        embed_index: u64,
    },
    /// A required field name or value is absent; the binding never fabricates an empty value.
    #[error("received embed field text is missing")]
    MissingFieldText {
        /// Original message embed-array index.
        embed_index: u64,
        /// Original field-array index, before field ordering.
        field_index: u64,
        /// Required string that was omitted.
        field: FfiEmbedEditField,
    },
    /// A newer shared fidelity refusal is unknown to this binding version.
    #[error("custom embed replacement is unsupported")]
    Unsupported,
}

#[uniffi::export]
impl FfiMessage {
    /// Derives the complete custom-embed replacement from this original immutable SDK revision.
    ///
    /// Known crawler link embeds are excluded because the backend owns them separately. The
    /// returned custom list and its ordered fields preserve supported optional input values.
    /// This pure projection neither grants edit permission nor checks the latest server state.
    ///
    /// For an ordinary edit, null `embeds` retains existing custom embeds; an explicit empty
    /// list clears them; a derived list requests complete replacement. Backend validation and
    /// SDK operation admission remain authoritative. A refusal must never be replaced with an
    /// empty or partial list; null still permits text-only editing without losing protected media.
    ///
    /// # Errors
    /// Returns the shared typed fidelity refusal for an unknown source, protected media,
    /// unsupported component/video or absent required field text. No partial list is returned.
    pub fn editable_custom_embeds(&self) -> Result<Vec<FfiEmbedInput>, FfiEmbedEditError> {
        ui::editable_custom_embeds(&self.inner)
            .map(|embeds| embeds.iter().map(Into::into).collect())
            .map_err(Into::into)
    }
}

impl From<ui::EmbedEditError> for FfiEmbedEditError {
    fn from(error: ui::EmbedEditError) -> Self {
        match error {
            ui::EmbedEditError::UnrecognizedSource { embed_index } => Self::UnrecognizedSource {
                embed_index: embed_index as u64,
            },
            ui::EmbedEditError::ProtectedMedia { embed_index, media } => Self::ProtectedMedia {
                embed_index: embed_index as u64,
                media: match media {
                    ui::EmbedEditMedia::Thumbnail => FfiEmbedEditMedia::Thumbnail,
                    ui::EmbedEditMedia::Image => FfiEmbedEditMedia::Image,
                    ui::EmbedEditMedia::AuthorIcon => FfiEmbedEditMedia::AuthorIcon,
                    ui::EmbedEditMedia::FooterIcon => FfiEmbedEditMedia::FooterIcon,
                    _ => FfiEmbedEditMedia::Unsupported,
                },
            },
            ui::EmbedEditError::UnsupportedComponent {
                embed_index,
                component,
            } => Self::UnsupportedComponent {
                embed_index: embed_index as u64,
                component: match component {
                    ui::EmbedEditComponent::Provider => FfiEmbedEditComponent::Provider,
                    ui::EmbedEditComponent::PlayerUrl => FfiEmbedEditComponent::PlayerUrl,
                    _ => FfiEmbedEditComponent::Unsupported,
                },
            },
            ui::EmbedEditError::UnsupportedVideo { embed_index } => Self::UnsupportedVideo {
                embed_index: embed_index as u64,
            },
            ui::EmbedEditError::MissingFieldText {
                embed_index,
                field_index,
                field,
            } => Self::MissingFieldText {
                embed_index: embed_index as u64,
                field_index: field_index as u64,
                field: match field {
                    ui::EmbedEditField::Name => FfiEmbedEditField::Name,
                    ui::EmbedEditField::Value => FfiEmbedEditField::Value,
                    _ => FfiEmbedEditField::Unsupported,
                },
            },
            _ => Self::Unsupported,
        }
    }
}
