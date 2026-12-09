//! Typed reasons why a received custom-embed list cannot become a faithful replacement.

/// Protected media whose original public input is not present in the received record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EmbedEditMedia {
    /// The embed's thumbnail, including a relayed attachment image.
    Thumbnail,
    /// The embed's main image.
    Image,
    /// The author's relayed icon.
    AuthorIcon,
    /// A received footer icon, for which the pinned custom input has no field.
    FooterIcon,
}

/// Received presentation components without an authored input counterpart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EmbedEditComponent {
    /// A provider identity on a custom embed.
    Provider,
    /// A provider-player address on a custom embed.
    PlayerUrl,
}

/// A required field string that cannot be fabricated from absence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EmbedEditField {
    /// The field's name.
    Name,
    /// The field's value.
    Value,
}

/// Failure to derive the complete custom-embed replacement from a received revision.
/// Indices are zero-based positions in the original message/field arrays, before ordering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EmbedEditError {
    /// The embed is neither a known crawler link nor a known custom embed.
    UnrecognizedSource {
        /// Position in the original message's embed array.
        embed_index: usize,
    },
    /// Relayed or opaque media cannot be reconstructed as a public source.
    ProtectedMedia {
        /// Position in the original message's embed array.
        embed_index: usize,
        /// The first protected component in this embed.
        media: EmbedEditMedia,
    },
    /// An authored replacement cannot represent this received component.
    UnsupportedComponent {
        /// Position in the original message's embed array.
        embed_index: usize,
        /// The component whose loss prevents a faithful replacement.
        component: EmbedEditComponent,
    },
    /// A video's original supported public HTTPS source and MIME are not both available.
    UnsupportedVideo {
        /// Position in the original message's embed array.
        embed_index: usize,
    },
    /// A required input field string is absent from the received record.
    MissingFieldText {
        /// Position in the original message's embed array.
        embed_index: usize,
        /// Position in the original embed's field array, before sorting.
        field_index: usize,
        /// The missing required string; an explicit empty string is preserved instead.
        field: EmbedEditField,
    },
}

impl std::fmt::Display for EmbedEditError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "custom embed replacement cannot be derived: {self:?}"
        )
    }
}

impl std::error::Error for EmbedEditError {}
