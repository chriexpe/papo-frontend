//! Typed author-supplied embed inputs; SDK admission and the backend validate their semantics.

use papo_sdk_ui::sdk;

#[derive(Clone, Default, uniffi::Record)]
pub struct FfiEmbedAuthorInput {
    pub name: Option<String>,
    pub url: Option<String>,
    pub icon_url: Option<String>,
}

#[derive(Clone, Default, uniffi::Record)]
pub struct FfiEmbedFooterInput {
    pub text: Option<String>,
}

#[derive(Clone, uniffi::Record)]
pub struct FfiEmbedFieldInput {
    pub name: String,
    pub value: String,
    pub inline: Option<bool>,
}

#[derive(Clone, Default, uniffi::Record)]
pub struct FfiEmbedMediaInput {
    pub url: Option<String>,
    pub attachment_name: Option<String>,
    pub mime_type: Option<String>,
}

#[derive(Clone, Default, uniffi::Record)]
pub struct FfiEmbedInput {
    pub title: Option<String>,
    pub description: Option<String>,
    pub url: Option<String>,
    pub color: Option<String>,
    pub site_name: Option<String>,
    pub author: Option<FfiEmbedAuthorInput>,
    pub footer: Option<FfiEmbedFooterInput>,
    pub thumbnail: Option<FfiEmbedMediaInput>,
    pub image: Option<FfiEmbedMediaInput>,
    pub video: Option<FfiEmbedMediaInput>,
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
