//! Bare web addresses made links by the parser: kept whole through Markdown's emphasis, left
//! alone in code, Markdown links and image fallbacks, and inside spoilers and formatting.

use super::tests::{ID_A, blocks, only_paragraph, plain_text, text_runs};
use super::*;

const PLAIN: TextStyle = TextStyle {
    bold: false,
    italic: false,
    strikethrough: false,
};

/// The one run `source` parses to: its text, its style and where it leads.
fn single_run(source: &str) -> (String, TextStyle, Option<String>) {
    let parsed = blocks(source);
    match text_runs(only_paragraph(&parsed)).as_slice() {
        [(text, style, link)] => ((*text).to_owned(), *style, link.map(str::to_owned)),
        other => panic!("expected one run for {source:?}, got {other:?}"),
    }
}

#[test]
fn a_bare_address_is_a_link_outside_code_and_markdown_links() {
    let parsed = blocks("olha https://www.instagram.com/reel/Bu1/. e www.papo.example");
    let runs = text_runs(only_paragraph(&parsed));
    assert!(
        runs.iter()
            .any(|(t, _, l)| *t == "https://www.instagram.com/reel/Bu1/"
                && *l == Some("https://www.instagram.com/reel/Bu1/")),
        "{runs:?}"
    );
    assert!(
        runs.iter()
            .any(|(t, _, l)| *t == "www.papo.example" && *l == Some("https://www.papo.example")),
        "{runs:?}"
    );
    assert_eq!(
        plain_text(&parsed),
        "olha https://www.instagram.com/reel/Bu1/. e www.papo.example",
        "the text is kept as typed"
    );
    // In code it stays code; a Markdown link keeps its own target.
    let code = blocks("`https://e.com`");
    assert!(matches!(only_paragraph(&code), [Inline::Code(_)]));
    let labelled = blocks("[https://a.com](https://b.com)");
    let runs = text_runs(only_paragraph(&labelled));
    assert!(
        runs.iter().all(|(_, _, l)| *l == Some("https://b.com")),
        "{runs:?}"
    );
}

#[test]
fn a_bare_address_keeps_spoilers_and_mentions_around_it() {
    let spoiled = blocks("||https://e.com/x||");
    match only_paragraph(&spoiled) {
        [Inline::Spoiler(inner)] => {
            let runs = text_runs(inner);
            assert!(
                runs.iter().any(|(_, _, l)| *l == Some("https://e.com/x")),
                "{runs:?}"
            );
        }
        other => panic!("expected a spoiler, got {other:?}"),
    }
    let mixed = blocks(&format!("@mention(<@{ID_A}>) https://e.com"));
    let inlines = only_paragraph(&mixed);
    assert!(
        inlines
            .iter()
            .any(|inline| matches!(inline, Inline::Mention { .. }))
    );
    assert!(
        text_runs(inlines)
            .iter()
            .any(|(_, _, l)| *l == Some("https://e.com"))
    );
}

#[test]
fn emphasis_markers_inside_an_address_stay_in_it() {
    for address in [
        "https://github.com/user/repo/blob/main/__init__.py",
        "https://example.com/_private_/file.txt",
    ] {
        assert_eq!(
            single_run(address),
            (address.to_owned(), PLAIN, Some(address.to_owned()))
        );
        assert_eq!(plain_text(&blocks(address)), address);
    }
}

#[test]
fn formatting_around_an_address_still_applies_without_its_markers() {
    let bold = TextStyle {
        bold: true,
        ..PLAIN
    };
    assert_eq!(
        single_run("**https://example.com/file**"),
        (
            "https://example.com/file".to_owned(),
            bold,
            Some("https://example.com/file".to_owned())
        )
    );
    let italic = TextStyle {
        italic: true,
        ..PLAIN
    };
    assert_eq!(
        single_run("_https://e.com/a_b_"),
        (
            "https://e.com/a_b".to_owned(),
            italic,
            Some("https://e.com/a_b".to_owned())
        )
    );
}

#[test]
fn an_escaped_marker_in_an_address_is_read_once() {
    assert_eq!(
        single_run(r"https://e.com/\_a\_/b"),
        (
            "https://e.com/_a_/b".to_owned(),
            PLAIN,
            Some("https://e.com/_a_/b".to_owned())
        )
    );
}

#[test]
fn a_spoiled_address_with_markers_stays_whole() {
    let spoiled = blocks("||https://e.com/_a_/b||");
    match only_paragraph(&spoiled) {
        [Inline::Spoiler(inner)] => assert_eq!(
            text_runs(inner),
            [("https://e.com/_a_/b", PLAIN, Some("https://e.com/_a_/b"))]
        ),
        other => panic!("expected a spoiler, got {other:?}"),
    }
}

#[test]
fn markers_in_code_links_and_images_are_untouched() {
    let code = blocks("`https://e.com/__init__.py`");
    assert_eq!(
        only_paragraph(&code),
        [Inline::Code("https://e.com/__init__.py".into())]
    );
    assert_eq!(
        single_run("[x](https://e.com/_a_/b)"),
        (
            "x".to_owned(),
            PLAIN,
            Some("https://e.com/_a_/b".to_owned())
        )
    );
    assert_eq!(
        single_run("<https://e.com/_a_/b>"),
        (
            "https://e.com/_a_/b".to_owned(),
            PLAIN,
            Some("https://e.com/_a_/b".to_owned())
        )
    );
    assert_eq!(
        single_run("![alt](https://e.com/_a_.png)"),
        (
            "alt".to_owned(),
            PLAIN,
            Some("https://e.com/_a_.png".to_owned())
        )
    );
    match blocks("```\nhttps://e.com/_a_/b\n```").as_slice() {
        [Block::CodeBlock { text, .. }] => assert_eq!(text, "https://e.com/_a_/b"),
        other => panic!("expected a code block, got {other:?}"),
    }
}

#[test]
fn an_address_in_capitals_is_a_link() {
    assert_eq!(
        single_run("WWW.example.com"),
        (
            "WWW.example.com".to_owned(),
            PLAIN,
            Some("https://WWW.example.com".to_owned())
        )
    );
}
