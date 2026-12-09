//! Finite received-embed fixtures delivered through authenticated history, never direct FFI messages.

use papo_sdk_ui::sdk;

use crate::{
    error::FfiError,
    production_proof::{FfiProductionProof, FfiProofServer},
    production_proof_seed::failure,
};

/// Fixed input shape for the generated embed-authoring proof, absent from production libraries.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum FfiProofEmbedAuthoring {
    /// Two media-free custom embeds around a separately owned crawler link.
    Editable,
    /// An editable custom embed followed by a custom embed with protected image media.
    ProtectedImage,
    /// An editable custom embed followed by a custom embed with a protected author icon.
    ProtectedAuthor,
}

#[uniffi::export]
impl FfiProductionProof {
    /// Seeds one message by the fixture's registered user, before its first login/history read.
    /// Returns only its identity; Kotlin must obtain the original message through the real SDK.
    ///
    /// The fixed wire data covers received authoring fidelity. It does not replace backend input
    /// validation or fabricate an authorized message capability on the foreign boundary.
    ///
    /// # Errors
    /// Returns invalid channel/fixture data, closed fixture, or failure of the bounded seed task.
    pub async fn prepare_embed_authoring(
        &self,
        server: FfiProofServer,
        channel: u32,
        scenario: FfiProofEmbedAuthoring,
    ) -> Result<String, FfiError> {
        let channel_id = self.seed(server).channel(channel)?;
        let mut messages = self.seed(server).publish(channel, 1)?;
        let message = messages.first_mut().ok_or(FfiError::InvalidInput)?;
        message.author_id = Some(self.registered_user(server).to_owned());
        message.content = Some("custom embed authoring fixture".into());
        message.embeds = Some(embeds(scenario));
        let id = message.id.clone().ok_or(FfiError::InvalidInput)?;
        self.with_server(server, move |server| async move {
            server
                .seed_messages(&channel_id, messages)
                .await
                .map_err(failure)?;
            Ok(id)
        })
        .await
    }
}

fn embeds(scenario: FfiProofEmbedAuthoring) -> Vec<sdk::Embed> {
    let first = sdk::Embed {
        id: Some("00000000-0000-4000-8000-00000000e001".into()),
        source_type: Some("custom".into()),
        fetch_method: Some("manual".into()),
        title: Some("first custom".into()),
        description: Some(String::new()),
        author: Some(sdk::EmbedAuthor {
            name: Some("author".into()),
            url: None,
            media: None,
        }),
        footer: Some(sdk::EmbedFooter {
            text: Some(String::new()),
            icon: None,
        }),
        fields: Some(vec![
            sdk::EmbedField {
                position: Some(1),
                name: Some("second".into()),
                value: Some(String::new()),
                inline: None,
            },
            sdk::EmbedField {
                position: Some(0),
                name: Some("first".into()),
                value: Some("value".into()),
                inline: Some(true),
            },
        ]),
        ..sdk::Embed::default()
    };
    let mut second = sdk::Embed {
        id: Some("00000000-0000-4000-8000-00000000e002".into()),
        source_type: Some("custom".into()),
        fetch_method: Some("manual".into()),
        title: Some("second custom".into()),
        fields: Some(Vec::new()),
        ..sdk::Embed::default()
    };
    let protected = sdk::EmbedMedia {
        mime_type: Some("image/png".into()),
        width: Some(1),
        height: Some(1),
        ..sdk::EmbedMedia::default()
    };
    match scenario {
        FfiProofEmbedAuthoring::Editable => {
            let link = sdk::Embed {
                id: Some("00000000-0000-4000-8000-00000000e003".into()),
                source_type: Some("link".into()),
                image: Some(protected),
                ..sdk::Embed::default()
            };
            vec![first, link, second]
        }
        FfiProofEmbedAuthoring::ProtectedImage => {
            second.image = Some(protected);
            vec![first, second]
        }
        FfiProofEmbedAuthoring::ProtectedAuthor => {
            second.author = Some(sdk::EmbedAuthor {
                name: Some("protected author".into()),
                url: None,
                media: Some(protected),
            });
            vec![first, second]
        }
    }
}
