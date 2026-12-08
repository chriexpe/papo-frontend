//! Typed author-supplied embed inputs; SDK admission and the backend validate their semantics.

use papo_sdk_ui::sdk;

/// Optional author attribution supplied as part of an outgoing embed.
#[derive(Clone, Default, uniffi::Record)]
pub struct FfiEmbedAuthorInput {
    /// Author display name; absence omits the backend field.
    pub name: Option<String>,
    /// Author link passed to the SDK/backend for validation.
    pub url: Option<String>,
    /// Encoded author-icon URL reference; this is not an image byte buffer.
    pub icon_url: Option<String>,
}

/// Optional footer content for an outgoing embed.
#[derive(Clone, Default, uniffi::Record)]
pub struct FfiEmbedFooterInput {
    /// Footer text; absence stays absent rather than becoming an empty string.
    pub text: Option<String>,
}

/// One ordered name/value field in an authored embed.
#[derive(Clone, uniffi::Record)]
pub struct FfiEmbedFieldInput {
    /// Required field label, validated by ordinary SDK/backend admission.
    pub name: String,
    /// Required field value, preserving the author's supplied text.
    pub value: String,
    /// Optional inline-layout request; omission preserves the backend default.
    pub inline: Option<bool>,
}

/// Authored embed media reference; source validation and attachment resolution remain in the SDK.
#[derive(Clone, Default, uniffi::Record)]
pub struct FfiEmbedMediaInput {
    /// Optional external encoded-media URL; no decoded frames or pixels cross this record.
    pub url: Option<String>,
    /// Optional attachment-name reference carried with the outgoing message.
    pub attachment_name: Option<String>,
    /// Declared MIME type retained as input, without asserting the resource's actual encoding.
    pub mime_type: Option<String>,
}

/// Typed author-supplied embed input, preserving omission for every optional backend field.
#[derive(Clone, Default, uniffi::Record)]
pub struct FfiEmbedInput {
    /// Optional embed heading.
    pub title: Option<String>,
    /// Optional body text in the embed.
    pub description: Option<String>,
    /// Optional embed destination URL, passed through ordinary validation.
    pub url: Option<String>,
    /// Optional backend color representation; the binding does not replace it with a native color.
    pub color: Option<String>,
    /// Optional source/site display label.
    pub site_name: Option<String>,
    /// Optional author attribution block.
    pub author: Option<FfiEmbedAuthorInput>,
    /// Optional footer block.
    pub footer: Option<FfiEmbedFooterInput>,
    /// Optional thumbnail source reference.
    pub thumbnail: Option<FfiEmbedMediaInput>,
    /// Optional main-image source reference.
    pub image: Option<FfiEmbedMediaInput>,
    /// Optional encoded-video source reference.
    pub video: Option<FfiEmbedMediaInput>,
    /// Optional ordered fields; absence remains distinct from an explicitly empty field list.
    pub fields: Option<Vec<FfiEmbedFieldInput>>,
}

impl From<FfiEmbedMediaInput> for sdk::EmbedMediaInput {
    fn from(v: FfiEmbedMediaInput) -> Self {
        Self {
            url: v.url,
            attachment_name: v.attachment_name,
            mime_type: v.mime_type,
        }
    }
}
impl From<&sdk::EmbedMediaInput> for FfiEmbedMediaInput {
    fn from(v: &sdk::EmbedMediaInput) -> Self {
        Self {
            url: v.url.clone(),
            attachment_name: v.attachment_name.clone(),
            mime_type: v.mime_type.clone(),
        }
    }
}

impl From<FfiEmbedInput> for sdk::EmbedInput {
    fn from(v: FfiEmbedInput) -> Self {
        Self {
            title: v.title,
            description: v.description,
            url: v.url,
            color: v.color,
            site_name: v.site_name,
            author: v.author.map(|x| sdk::EmbedInputAuthor {
                name: x.name,
                url: x.url,
                icon_url: x.icon_url,
            }),
            footer: v.footer.map(|x| sdk::EmbedInputFooter { text: x.text }),
            thumbnail: v.thumbnail.map(Into::into),
            image: v.image.map(Into::into),
            video: v.video.map(Into::into),
            fields: v.fields.map(|x| {
                x.into_iter()
                    .map(|x| sdk::EmbedInputFieldsItem {
                        name: x.name,
                        value: x.value,
                        inline: x.inline,
                    })
                    .collect()
            }),
        }
    }
}
impl From<&sdk::EmbedInput> for FfiEmbedInput {
    fn from(v: &sdk::EmbedInput) -> Self {
        Self {
            title: v.title.clone(),
            description: v.description.clone(),
            url: v.url.clone(),
            color: v.color.clone(),
            site_name: v.site_name.clone(),
            author: v.author.as_ref().map(|x| FfiEmbedAuthorInput {
                name: x.name.clone(),
                url: x.url.clone(),
                icon_url: x.icon_url.clone(),
            }),
            footer: v.footer.as_ref().map(|x| FfiEmbedFooterInput {
                text: x.text.clone(),
            }),
            thumbnail: v.thumbnail.as_ref().map(Into::into),
            image: v.image.as_ref().map(Into::into),
            video: v.video.as_ref().map(Into::into),
            fields: v.fields.as_ref().map(|x| {
                x.iter()
                    .map(|x| FfiEmbedFieldInput {
                        name: x.name.clone(),
                        value: x.value.clone(),
                        inline: x.inline,
                    })
                    .collect()
            }),
        }
    }
}
