//! Received-wire fidelity, ordered replacement and explicit protected-media refusals.

use papo_sdk::{EmbedAuthor, EmbedFooter};
use serde_json::json;

use super::*;

fn message(embeds: Vec<Embed>) -> Message {
    Message {
        embeds: Some(embeds),
        ..Message::default()
    }
}

fn custom() -> Embed {
    Embed {
        source_type: Some("custom".into()),
        ..Embed::default()
    }
}

#[test]
fn media_free_received_fields_round_trip_without_inventing_optional_values() {
    let received: Embed = serde_json::from_value(json!({
        "source_type": "custom", "fetch_method": "manual", "id": "server-owned-id",
        "created_at": "2026-01-01T00:00:00Z", "title": "first", "description": "",
        "url": "https://example.invalid/page", "color": "#123456", "site_name": "",
        "author": { "name": "", "url": "https://example.invalid/author" },
        "footer": { "text": "" },
        "fields": [
            { "position": 2, "name": "third", "value": "3", "inline": false },
            { "position": 0, "name": "first", "value": "1", "inline": true },
            { "position": 1, "name": "second", "value": "" }
        ]
    }))
    .unwrap();
    let inputs = editable_custom_embeds(&message(vec![received])).unwrap();
    assert_eq!(
        serde_json::to_value(&inputs).unwrap(),
        json!([{
        "title": "first", "description": "", "url": "https://example.invalid/page",
        "color": "#123456", "site_name": "",
        "author": { "name": "", "url": "https://example.invalid/author" },
        "footer": { "text": "" },
        "fields": [
            { "name": "first", "value": "1", "inline": true },
            { "name": "second", "value": "" },
            { "name": "third", "value": "3", "inline": false }
        ]
        }])
    );
}

#[test]
fn custom_list_order_and_absent_versus_empty_blocks_are_preserved() {
    let first = Embed {
        title: Some("first".into()),
        ..custom()
    };
    let second = Embed {
        title: Some("second".into()),
        author: Some(EmbedAuthor::default()),
        footer: Some(EmbedFooter::default()),
        fields: Some(Vec::new()),
        ..custom()
    };
    let link = Embed {
        source_type: Some("link".into()),
        image: Some(EmbedMedia::default()),
        ..Embed::default()
    };
    let inputs = editable_custom_embeds(&message(vec![first, link, second])).unwrap();
    assert_eq!(
        serde_json::to_value(inputs).unwrap(),
        json!([
            { "title": "first" },
            { "title": "second", "author": {}, "footer": {}, "fields": [] }
        ])
    );
    assert!(
        editable_custom_embeds(&Message::default())
            .unwrap()
            .is_empty()
    );
    assert!(
        editable_custom_embeds(&message(Vec::new()))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn tied_and_absent_field_positions_keep_the_existing_shared_stable_order() {
    let mut embed = custom();
    embed.fields = Some(
        [None, Some(1), Some(0), Some(1), None]
            .into_iter()
            .enumerate()
            .map(|(index, position)| EmbedField {
                position,
                name: Some(index.to_string()),
                value: Some(String::new()),
                inline: None,
            })
            .collect(),
    );
    let inputs = editable_custom_embeds(&message(vec![embed])).unwrap();
    let names: Vec<_> = inputs[0]
        .fields
        .as_ref()
        .unwrap()
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    assert_eq!(names, ["2", "1", "3", "0", "4"]);
}

#[test]
fn every_protected_component_refuses_the_complete_mixed_list() {
    let variants = [
        (
            Embed {
                thumbnail: Some(EmbedMedia::default()),
                ..custom()
            },
            EmbedEditMedia::Thumbnail,
        ),
        (
            Embed {
                image: Some(EmbedMedia {
                    url: Some("https://example.invalid/not-an-authoring-source".into()),
                    ..EmbedMedia::default()
                }),
                ..custom()
            },
            EmbedEditMedia::Image,
        ),
        (
            Embed {
                author: Some(EmbedAuthor {
                    media: Some(EmbedMedia::default()),
                    ..EmbedAuthor::default()
                }),
                ..custom()
            },
            EmbedEditMedia::AuthorIcon,
        ),
        (
            Embed {
                footer: Some(EmbedFooter {
                    icon: Some(EmbedMedia::default()),
                    ..EmbedFooter::default()
                }),
                ..custom()
            },
            EmbedEditMedia::FooterIcon,
        ),
    ];
    for (protected, media) in variants {
        let received = message(vec![custom(), protected, custom()]);
        assert_eq!(
            editable_custom_embeds(&received).err(),
            Some(EmbedEditError::ProtectedMedia {
                embed_index: 1,
                media,
            })
        );
        assert_eq!(received.embeds.as_ref().unwrap().len(), 3);
    }
}

#[test]
fn supported_public_custom_video_keeps_its_input_and_ignores_derived_dimensions() {
    let embed = Embed {
        video: Some(EmbedMedia {
            url: Some("https://example.invalid/clip.webm".into()),
            mime_type: Some("video/webm".into()),
            width: Some(640),
            height: Some(480),
            size_bytes: Some(1234),
        }),
        ..custom()
    };
    let inputs = editable_custom_embeds(&message(vec![embed])).unwrap();
    assert_eq!(
        serde_json::to_value(inputs).unwrap(),
        json!([{
            "video": { "url": "https://example.invalid/clip.webm", "mime_type": "video/webm" }
        }])
    );
}

#[test]
fn opaque_or_unsupported_video_never_becomes_public_authoring_input() {
    for (url, mime) in [
        (None, Some("video/mp4")),
        (Some("/embeds/opaque/video"), Some("video/mp4")),
        (Some("http://example.invalid/clip"), Some("video/mp4")),
        (Some("https://user@example.invalid/clip"), Some("video/mp4")),
        (Some("https://example.invalid:8443/clip"), Some("video/mp4")),
        (Some("https://example.invalid/clip"), None),
        (Some("https://example.invalid/clip"), Some("text/html")),
    ] {
        let embed = Embed {
            video: Some(EmbedMedia {
                url: url.map(str::to_owned),
                mime_type: mime.map(str::to_owned),
                ..EmbedMedia::default()
            }),
            ..custom()
        };
        assert_eq!(
            editable_custom_embeds(&message(vec![embed])).err(),
            Some(EmbedEditError::UnsupportedVideo { embed_index: 0 })
        );
    }
}

#[test]
fn unknown_source_and_unrepresentable_components_are_never_silently_dropped() {
    for source in [None, Some("future")] {
        let embed = Embed {
            source_type: source.map(str::to_owned),
            ..Embed::default()
        };
        assert_eq!(
            editable_custom_embeds(&message(vec![custom(), embed])).err(),
            Some(EmbedEditError::UnrecognizedSource { embed_index: 1 })
        );
    }
    for (embed, component) in [
        (
            Embed {
                provider: Some("future".into()),
                ..custom()
            },
            EmbedEditComponent::Provider,
        ),
        (
            Embed {
                embed_url: Some("https://example.invalid/player".into()),
                ..custom()
            },
            EmbedEditComponent::PlayerUrl,
        ),
    ] {
        assert_eq!(
            editable_custom_embeds(&message(vec![embed])).err(),
            Some(EmbedEditError::UnsupportedComponent {
                embed_index: 0,
                component,
            })
        );
    }
}

#[test]
fn missing_required_field_text_refuses_instead_of_fabricating_an_empty_string() {
    for (name, value, field) in [
        (None, Some("value".into()), EmbedEditField::Name),
        (Some("name".into()), None, EmbedEditField::Value),
    ] {
        let embed = Embed {
            fields: Some(vec![
                EmbedField {
                    name,
                    value,
                    position: Some(1),
                    inline: None,
                },
                EmbedField {
                    name: Some("first".into()),
                    value: Some(String::new()),
                    position: Some(0),
                    inline: None,
                },
            ]),
            ..custom()
        };
        assert_eq!(
            editable_custom_embeds(&message(vec![custom(), embed])).err(),
            Some(EmbedEditError::MissingFieldText {
                embed_index: 1,
                field_index: 0,
                field,
            })
        );
    }
}
