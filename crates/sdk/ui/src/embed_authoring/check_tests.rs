//! The backend's embed rules as the SDK checks them, and the authored preview card.

use papo_sdk::{
    EmbedInput, EmbedInputAuthor, EmbedInputFieldsItem, EmbedInputFooter, EmbedMediaInput,
};

use super::{
    EmbedInputIssue, EmbedInputPart as Part, EmbedInputProblem as Problem, authored_card,
    check_custom_embeds,
};

fn titled(title: &str) -> EmbedInput {
    EmbedInput {
        title: Some(title.into()),
        ..EmbedInput::default()
    }
}

fn picture(url: Option<&str>, name: Option<&str>, mime: Option<&str>) -> EmbedMediaInput {
    EmbedMediaInput {
        url: url.map(Into::into),
        attachment_name: name.map(Into::into),
        mime_type: mime.map(Into::into),
    }
}

/// The (part, problem) pairs one embed breaks, with no message files.
fn broken(input: EmbedInput) -> Vec<(Part, Problem)> {
    broken_with(input, &[])
}

fn broken_with(input: EmbedInput, files: &[&str]) -> Vec<(Part, Problem)> {
    let files: Vec<String> = files.iter().map(|name| (*name).to_owned()).collect();
    check_custom_embeds(&[input], &files)
        .into_iter()
        .map(|issue| (issue.part, issue.problem))
        .collect()
}

#[test]
fn a_complete_embed_within_every_limit_passes() {
    let input = EmbedInput {
        title: Some("Release".into()),
        description: Some("Notes".into()),
        url: Some("https://example.com:443/notes".into()),
        color: Some("#1A2b3C".into()),
        site_name: Some("Example".into()),
        author: Some(EmbedInputAuthor {
            name: Some("Ana".into()),
            url: Some("http://example.com/ana".into()),
            icon_url: Some("https://example.com/ana.png".into()),
        }),
        footer: Some(EmbedInputFooter {
            text: Some("v1".into()),
        }),
        thumbnail: Some(picture(None, Some("shot.png"), Some("image/png"))),
        image: Some(picture(Some("https://example.com/a.webp"), None, None)),
        video: Some(picture(
            Some("https://example.com/a.mp4"),
            None,
            Some("video/MP4; codecs=avc1"),
        )),
        fields: Some(vec![EmbedInputFieldsItem {
            name: "Size".into(),
            value: "2 MB".into(),
            inline: Some(true),
        }]),
    };
    assert_eq!(broken_with(input, &["shot.png", "other.png"]), vec![]);
}

#[test]
fn limits_count_unicode_scalars_and_the_text_of_all_embeds_together() {
    assert_eq!(broken(titled(&"🙂".repeat(256))), vec![]);
    assert_eq!(
        broken(titled(&"a".repeat(257))),
        vec![(Part::Title, Problem::TooLong { limit: 256 })]
    );
    let long = EmbedInput {
        description: Some("d".repeat(3500)),
        ..EmbedInput::default()
    };
    let issues = check_custom_embeds(&[long.clone(), long], &[]);
    assert_eq!(
        issues,
        vec![EmbedInputIssue {
            embed_index: 0,
            part: Part::TotalText,
            problem: Problem::TooLong { limit: 6000 },
        }]
    );
    let eleven = vec![titled("t"); 11];
    assert_eq!(
        check_custom_embeds(&eleven, &[])[0].problem,
        Problem::TooMany { limit: 10 }
    );
    let fields = EmbedInput {
        fields: Some(vec![
            EmbedInputFieldsItem {
                name: "n".into(),
                value: "v".into(),
                inline: None,
            };
            26
        ]),
        ..EmbedInput::default()
    };
    assert_eq!(
        broken(fields),
        vec![(Part::Fields, Problem::TooMany { limit: 25 })]
    );
}

#[test]
fn colours_links_and_an_empty_card_are_refused_as_the_backend_does() {
    let with = |change: fn(&mut EmbedInput)| {
        let mut input = titled("t");
        change(&mut input);
        broken(input)
    };
    assert_eq!(
        with(|input| input.color = Some("#12345G".into())),
        vec![(Part::Colour, Problem::Colour)]
    );
    for url in [
        "ftp://example.com",
        "https://user@example.com",
        "https://example.com:8443",
        "example.com",
    ] {
        let mut input = titled("t");
        input.url = Some(url.into());
        assert_eq!(broken(input), vec![(Part::Link, Problem::Link)], "{url}");
    }
    // The backend fetches an author icon, so it must be HTTPS.
    assert_eq!(
        with(|input| {
            input.author = Some(EmbedInputAuthor {
                icon_url: Some("http://example.com/i.png".into()),
                ..EmbedInputAuthor::default()
            });
        }),
        vec![(Part::AuthorIcon, Problem::Link)]
    );
    assert_eq!(
        broken(EmbedInput::default()),
        vec![(Part::Embed, Problem::Empty)]
    );
}

#[test]
fn a_picture_is_exactly_one_of_the_messages_files_or_an_https_link() {
    let thumb = |media: EmbedMediaInput| EmbedInput {
        thumbnail: Some(media),
        ..titled("t")
    };
    let refused = vec![(Part::Thumbnail, Problem::Attachment)];
    assert_eq!(
        broken_with(thumb(picture(None, Some("a.png"), None)), &[]),
        refused
    );
    assert_eq!(
        broken_with(
            thumb(picture(None, Some("a.png"), None)),
            &["a.png", "a.png"]
        ),
        refused
    );
    assert_eq!(
        broken_with(
            thumb(picture(
                Some("https://example.com/a.png"),
                Some("a.png"),
                None
            )),
            &["a.png"]
        ),
        refused
    );
    assert_eq!(
        broken_with(
            thumb(picture(None, Some("dir/a.png"), None)),
            &["dir/a.png"]
        ),
        refused
    );
    assert_eq!(
        broken(thumb(picture(
            Some("https://example.com/a.bmp"),
            None,
            Some("image/bmp")
        ))),
        vec![(Part::Thumbnail, Problem::MediaType)]
    );
    assert_eq!(
        broken(thumb(picture(Some("http://example.com/a.png"), None, None))),
        vec![(Part::Thumbnail, Problem::Link)]
    );
}

#[test]
fn a_video_is_an_https_link_with_a_video_type() {
    let video = |media: EmbedMediaInput| EmbedInput {
        video: Some(media),
        ..titled("t")
    };
    assert_eq!(
        broken(video(picture(
            Some("https://example.com/a.mp4"),
            None,
            None
        ))),
        vec![(Part::Video, Problem::MediaType)]
    );
    assert_eq!(
        broken_with(
            video(picture(None, Some("a.mp4"), Some("video/mp4"))),
            &["a.mp4"]
        ),
        vec![
            (Part::Video, Problem::Attachment),
            (Part::Video, Problem::Link)
        ]
    );
}

#[test]
fn an_authored_card_shows_the_text_in_order_and_no_media() {
    let input = EmbedInput {
        title: Some("Release".into()),
        url: Some("https://example.com/notes".into()),
        color: Some("#102030".into()),
        image: Some(picture(Some("https://example.com/a.png"), None, None)),
        video: Some(picture(
            Some("https://www.youtube.com/watch?v=abc"),
            None,
            Some("video/mp4"),
        )),
        fields: Some(vec![
            EmbedInputFieldsItem {
                name: "First".into(),
                value: "1".into(),
                inline: None,
            },
            EmbedInputFieldsItem {
                name: "Second".into(),
                value: "2".into(),
                inline: None,
            },
        ]),
        ..EmbedInput::default()
    };
    let card = authored_card(&input).unwrap();
    assert_eq!(card.title.as_deref(), Some("Release"));
    assert_eq!(card.colour, Some([0x10, 0x20, 0x30]));
    assert_eq!(
        card.fields
            .iter()
            .map(|field| field.label.as_str())
            .collect::<Vec<_>>(),
        ["First", "Second"]
    );
    assert!(card.picture.is_none() && card.video.is_none() && card.track.is_none());
    // Media alone draws no card text.
    let media_only = EmbedInput {
        image: Some(picture(Some("https://example.com/a.png"), None, None)),
        ..EmbedInput::default()
    };
    assert!(authored_card(&media_only).is_none());
}
