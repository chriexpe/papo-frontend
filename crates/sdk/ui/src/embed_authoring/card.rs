//! The card an authored custom embed will draw as, for an editor's preview: the same anatomy a
//! received custom embed gets (`link_preview`), from text alone. Pictures, videos and provider
//! players are left out: nothing the author typed is fetched before the backend relays it.

use papo_sdk::{Embed, EmbedAuthor, EmbedField, EmbedFooter, EmbedInput, Uuid};

use crate::{LinkCard, LinkPreview, link_preview};

/// The card `input` draws as once sent, without its media; `None` when it would show nothing
/// but media. The card's embed identity is nil: it has none yet.
#[must_use]
pub fn authored_card(input: &EmbedInput) -> Option<LinkCard> {
    let embed = Embed {
        id: Some(Uuid::nil().to_string()),
        source_type: Some("custom".into()),
        fetch_method: Some("manual".into()),
        url: input.url.clone(),
        title: input.title.clone(),
        description: input.description.clone(),
        color: input.color.clone(),
        site_name: input.site_name.clone(),
        author: input.author.as_ref().map(|author| EmbedAuthor {
            name: author.name.clone(),
            url: author.url.clone(),
            media: None,
        }),
        footer: input.footer.as_ref().map(|footer| EmbedFooter {
            text: footer.text.clone(),
            icon: None,
        }),
        fields: input.fields.as_ref().map(|fields| {
            fields
                .iter()
                .zip(0_i64..)
                .map(|(field, position)| EmbedField {
                    position: Some(position),
                    name: Some(field.name.clone()),
                    value: Some(field.value.clone()),
                    inline: field.inline,
                })
                .collect()
        }),
        ..Embed::default()
    };
    match link_preview::preview(&embed)? {
        LinkPreview::Card(card) => Some(LinkCard {
            picture: None,
            video: None,
            track: None,
            ..*card
        }),
        LinkPreview::Media(_) => None,
    }
}
