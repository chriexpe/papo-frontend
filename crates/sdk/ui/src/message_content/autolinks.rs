//! Bare web addresses in message text, as GitHub's extended autolinks read them: `https://…`,
//! `http://…` and `www.…` become links without Markdown. An address starts a word (after
//! whitespace, an opening bracket or quote, an emphasis or spoiler marker) and runs to the next
//! whitespace, `<` or `|`; trailing punctuation (`.,:;!?*_~'"`) stays out of it, and so does a
//! closing `)` with no `(` to match inside it. `www.…` links to `https://www.…`.
//!
//! Only text outside code, Markdown links and image fallbacks is scanned (`tokens`), and every
//! link still passes [`is_safe_href`]: no scheme but `http` and `https` is ever made here. The
//! Markdown markers inside an address were escaped before parsing (`address_markers`), so the
//! parsed text still holds it whole.

use std::ops::Range;

use crate::message_content::preprocess::is_safe_href;

/// What starts an address, and the scheme a `www.` one is given.
const STARTS: [&str; 3] = ["https://", "http://", "www."];

/// A run of `text`: plain, or an address and the link it opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Span {
    Plain(Range<usize>),
    Address { range: Range<usize>, url: String },
}

/// Whether `text` may hold an address: a cheap test before [`split`], as blind to case as it.
pub(crate) fn may_hold(text: &str) -> bool {
    text.contains("://")
        || text
            .as_bytes()
            .windows(4)
            .any(|window| window.eq_ignore_ascii_case(b"www."))
}

/// `text` cut into plain runs and addresses, in order, covering it whole.
pub(crate) fn split(text: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut plain_start = 0;
    let mut index = 0;
    while index < text.len() {
        if let Some((end, url)) = address_at(text, index) {
            if plain_start < index {
                spans.push(Span::Plain(plain_start..index));
            }
            spans.push(Span::Address {
                range: index..end,
                url,
            });
            index = end;
            plain_start = end;
            continue;
        }
        index += text[index..].chars().next().map_or(1, char::len_utf8);
    }
    if plain_start < text.len() {
        spans.push(Span::Plain(plain_start..text.len()));
    }
    spans
}

/// The address starting at byte `start` of `text`, if one does: where it ends, and its link.
fn address_at(text: &str, start: usize) -> Option<(usize, String)> {
    let rest = &text[start..];
    let prefix = STARTS
        .iter()
        .find(|prefix| starts_with_ignoring_case(rest, prefix))?;
    if !starts_a_word(text, start) {
        return None;
    }
    let run = rest
        .find(|ch: char| ch.is_whitespace() || ch == '<' || ch == '|')
        .unwrap_or(rest.len());
    let len = trimmed_len(&rest[..run]);
    // Nothing after the prefix is no address.
    if len <= prefix.len() {
        return None;
    }
    let address = &rest[..len];
    let url = if *prefix == "www." {
        format!("https://{address}")
    } else {
        address.to_owned()
    };
    let host_ok = url::Url::parse(&url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(|host| host.contains('.')))
        .unwrap_or(false);
    (host_ok && is_safe_href(&url)).then_some((start + len, url))
}

/// Whether byte `start` of `text` begins a word an address may start.
fn starts_a_word(text: &str, start: usize) -> bool {
    text[..start].chars().next_back().is_none_or(|before| {
        before.is_whitespace() || matches!(before, '(' | '[' | '"' | '\'' | '*' | '_' | '~' | '|')
    })
}

/// `address` less what ends a sentence rather than the address: trailing punctuation, and
/// closing brackets with no opening one inside it.
fn trimmed_len(address: &str) -> usize {
    let mut end = address.len();
    loop {
        let Some(last) = address[..end].chars().next_back() else {
            return end;
        };
        let trailing = matches!(
            last,
            '.' | ',' | ':' | ';' | '!' | '?' | '*' | '_' | '~' | '\'' | '"'
        );
        let unmatched = last == ')' && {
            let kept = &address[..end];
            kept.matches('(').count() < kept.matches(')').count()
        };
        if !(trailing || unmatched) {
            return end;
        }
        end -= last.len_utf8();
    }
}

fn starts_with_ignoring_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

#[cfg(test)]
mod tests {
    use super::{Span, split};

    fn addresses(text: &str) -> Vec<(&str, String)> {
        split(text)
            .into_iter()
            .filter_map(|span| match span {
                Span::Address { range, url } => Some((&text[range], url)),
                Span::Plain(_) => None,
            })
            .collect()
    }

    #[test]
    fn addresses_are_found_and_sentence_punctuation_stays_out() {
        assert_eq!(
            addresses("see https://example.com/a?b=1, ok."),
            [(
                "https://example.com/a?b=1",
                "https://example.com/a?b=1".to_owned()
            )]
        );
        assert_eq!(
            addresses("www.papo.example."),
            [("www.papo.example", "https://www.papo.example".to_owned())]
        );
        assert_eq!(
            addresses("(https://en.wikipedia.org/wiki/Papo_(app))"),
            [(
                "https://en.wikipedia.org/wiki/Papo_(app)",
                "https://en.wikipedia.org/wiki/Papo_(app)".to_owned()
            )]
        );
        assert_eq!(
            addresses("HTTPS://Example.com/Reel"),
            [(
                "HTTPS://Example.com/Reel",
                "HTTPS://Example.com/Reel".to_owned()
            )]
        );
    }

    #[test]
    fn only_web_addresses_that_start_a_word_are_links() {
        assert_eq!(addresses("xhttps://example.com"), []);
        assert_eq!(addresses("ftp://example.com mailto:a@b.c"), []);
        assert_eq!(addresses("https:// and http://localhost"), []);
        assert_eq!(addresses("www. alone"), []);
    }

    #[test]
    fn the_fast_test_is_as_blind_to_case_as_the_scan() {
        assert!(super::may_hold("WWW.example.com"));
        assert!(super::may_hold("HTTPS://e.com"));
        assert!(!super::may_hold("no address"));
    }

    #[test]
    fn the_spans_cover_the_text_whole() {
        let text = "a https://e.com b";
        let spans = split(text);
        assert_eq!(
            spans,
            [
                Span::Plain(0..2),
                Span::Address {
                    range: 2..15,
                    url: "https://e.com".to_owned()
                },
                Span::Plain(15..17),
            ]
        );
    }
}
