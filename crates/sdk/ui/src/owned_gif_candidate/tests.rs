//! Candidates preserve exact relay revisions and never replace the existing provider identity rule.

use super::*;
use papo_sdk::EmbedMedia;

fn id(value: u128) -> String {
    Uuid::from_u128(value).to_string()
}

#[test]
fn uploaded_and_relayed_candidates_keep_original_order_and_revisions() {
    let message = Message {
        attachments: Some(vec![
            Attachment {
                id: Some(id(1)),
                mime_type: Some("image/gif; charset=binary".into()),
                original_file_name: Some("one.gif".into()),
                ..Default::default()
            },
            Attachment {
                id: Some(id(2)),
                mime_type: Some("image/png".into()),
                original_file_name: Some("two.png".into()),
                ..Default::default()
            },
            Attachment {
                id: Some(id(3)),
                original_file_name: Some("THREE.GIF".into()),
                ..Default::default()
            },
        ]),
        embeds: Some(vec![Embed {
            id: Some(id(4)),
            source_type: Some("custom".into()),
            title: Some("relay".into()),
            image: Some(EmbedMedia {
                mime_type: Some("image/gif".into()),
                ..Default::default()
            }),
            created_at: Some("original-revision".into()),
            fetched_at: Some("exact-revision".into()),
            ..Default::default()
        }]),
        ..Default::default()
    };
    let candidates = owned_gif_candidates(&message);
    assert_eq!(
        candidates
            .iter()
            .map(|candidate| candidate.title.as_str())
            .collect::<Vec<_>>(),
        ["one.gif", "THREE.GIF", "relay"]
    );
    assert_eq!(
        candidates[0].source,
        OwnedGifSource::Attachment(Uuid::from_u128(1))
    );
    assert_eq!(
        candidates[1].source,
        OwnedGifSource::Attachment(Uuid::from_u128(3))
    );
    assert_eq!(
        candidates[2].source,
        OwnedGifSource::EmbedImage {
            embed: Uuid::from_u128(4),
            revision: "exact-revision".into()
        }
    );
}

#[test]
fn provider_giphy_keeps_its_existing_path_and_missing_or_oversized_sources_are_not_offered() {
    let provider = Embed {
        id: Some(id(5)),
        fetch_method: Some("gif".into()),
        url: Some("https://giphy.com/gifs/abc123".into()),
        image: Some(EmbedMedia {
            mime_type: Some("image/gif".into()),
            ..Default::default()
        }),
        fetched_at: Some("revision".into()),
        ..Default::default()
    };
    assert!(crate::favorite_gif_of(&provider).is_some());
    let no_revision = Embed {
        id: Some(id(6)),
        fetched_at: None,
        created_at: None,
        url: None,
        ..provider.clone()
    };
    let message = Message {
        attachments: Some(vec![Attachment {
            id: Some(id(7)),
            mime_type: Some("image/gif".into()),
            size_bytes: Some(i64::try_from(papo_sdk::MAX_ATTACHMENT_BYTES + 1).unwrap()),
            ..Default::default()
        }]),
        embeds: Some(vec![provider, no_revision]),
        ..Default::default()
    };
    assert_eq!(owned_gif_candidates(&message), [] as [OwnedGifCandidate; 0]);
}

#[test]
fn title_bound_respects_utf8_without_turning_display_text_into_authority() {
    let long = "🦀".repeat(1_100);
    let message = Message {
        attachments: Some(vec![Attachment {
            id: Some(id(8)),
            mime_type: Some("image/gif".into()),
            original_file_name: Some(long),
            ..Default::default()
        }]),
        ..Default::default()
    };
    let candidates = owned_gif_candidates(&message);
    assert_eq!(candidates[0].title.len(), 4096);
    assert_eq!(
        candidates[0].source,
        OwnedGifSource::Attachment(Uuid::from_u128(8))
    );
}
