//! Real parsed-content and source admission outcomes, without transport or proof harnesses.
use super::*;

fn project(source: &str) -> DirectMediaProjection {
    direct_media(&Message::default(), &MessageContent::parse(source))
}
fn text(content: &MessageContent) -> String {
    fn inline(nodes: &[Inline], output: &mut String) {
        for node in nodes {
            match node {
                Inline::Text { text, .. } | Inline::Code(text) => output.push_str(text),
                Inline::Spoiler(children) => inline(children, output),
                Inline::LineBreak => output.push('\n'),
                _ => {}
            }
        }
    }
    let mut output = String::new();
    for block in &content.blocks {
        if let Block::Paragraph(nodes) = block {
            inline(nodes, &mut output);
        }
    }
    output
}
#[test]
fn signed_sources_and_captions_keep_original_copy_content() {
    let source = "caption\nhttps://cdn.example/a.gif?token=A%2FB&x=1";
    let original = MessageContent::parse(source);
    let result = direct_media(&Message::default(), &original);
    assert_eq!(
        result.media[0].source,
        MediaSource::External("https://cdn.example/a.gif?token=A%2FB&x=1".into())
    );
    assert_eq!(text(&result.content), "caption");
    assert_eq!(text(&original), source);
}
#[test]
fn named_links_code_and_concealed_spoilers_never_fetch() {
    let source = "[named](https://cdn.example/a.gif) `https://cdn.example/b.png` ||https://cdn.example/c.mp4||";
    assert_eq!(project(source).media, Vec::<DirectMedia>::new());
    assert!(text(&project(source).content).contains("named"));
}
#[test]
fn explicit_extensionless_image_preserves_label_and_same_named_link() {
    let result =
        project("![A cat](https://cdn.example/image) [details](https://cdn.example/image)");
    assert_eq!(result.media.len(), 1);
    assert_eq!(result.media[0].kind, AttachmentKind::Image);
    assert_eq!(text(&result.content), "A cat details");
}
#[test]
fn duplicates_consume_one_slot_and_omitted_sources_remain_visible() {
    let result = project(
        "https://cdn.example/1.png https://cdn.example/1.png https://cdn.example/2.gif https://cdn.example/3.mp4 https://cdn.example/4.mp3",
    );
    assert_eq!(result.media.len(), 3);
    assert_eq!(text(&result.content), "https://cdn.example/4.mp3");
}
#[test]
fn ordinary_unsupported_and_non_https_links_remain_text() {
    for source in [
        "https://cdn.example/page",
        "https://cdn.example/a.svg",
        "http://cdn.example/a.png",
        "https://user:password@cdn.example/a.png",
    ] {
        let result = project(source);
        assert_eq!(result.media, Vec::<DirectMedia>::new(), "{source}");
        assert_eq!(text(&result.content), source);
    }
}
#[test]
fn classification_uses_path_and_format_without_changing_source() {
    for (source, kind) in [
        (
            "https://cdn.example/a.m4a?signature=x",
            AttachmentKind::Audio,
        ),
        ("https://cdn.example/a.webm", AttachmentKind::Video),
        ("https://cdn.example/a?format=png", AttachmentKind::Image),
    ] {
        assert_eq!(project(source).media[0].kind, kind);
    }
}

#[test]
fn backend_relay_wins_and_reserves_slots_before_direct_sources() {
    let address = "https://cdn.example/relay.gif";
    let message = Message {
        embeds: Some(vec![papo_sdk::Embed {
            id: Some(papo_sdk::Uuid::from_u128(1).to_string()),
            url: Some(address.into()),
            fetch_method: Some("gif".into()),
            image: Some(papo_sdk::EmbedMedia {
                mime_type: Some("image/gif".into()),
                ..Default::default()
            }),
            fetched_at: Some("2026-12-09T10:00:00Z".into()),
            ..Default::default()
        }]),
        ..Default::default()
    };
    let content = MessageContent::parse(&format!(
        "{address} https://cdn.example/a.png https://cdn.example/b.mp4 https://cdn.example/c.gif"
    ));
    let result = direct_media(&message, &content);
    assert_eq!(result.media.len(), 2);
    assert!(
        !result
            .media
            .iter()
            .any(|item| item.source == MediaSource::External(address.into()))
    );
    assert_eq!(text(&result.content), "https://cdn.example/c.gif");
}
