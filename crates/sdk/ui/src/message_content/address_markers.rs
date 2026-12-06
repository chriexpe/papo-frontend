//! Bare web addresses kept whole through Markdown. Before a message is parsed, the emphasis and
//! strikethrough markers inside each address (`_`, `*`, `~`) are backslash-escaped, so
//! `https://e.com/__init__.py` reaches `autolinks` as one run of text, not as `https://e.com/`
//! and a bold `init` whose underscores are gone. Markers around an address stay live
//! (`**https://e.com**` is bold): only what `autolinks` links is touched, never the trailing
//! punctuation it leaves out.
//!
//! An address is looked for where `autolinks` looks in the parsed text: it starts in text
//! outside code, HTML, Markdown links and images, and stops where one of those begins. Which
//! addresses become links, and where they lead, stays `autolinks`' and `tokens`' call.

use std::{borrow::Cow, ops::Range};

use pulldown_cmark::{Event, Options, Parser, Tag};

use crate::message_content::{
    autolinks::{self, Span},
    preprocess::odd_trailing_backslashes,
};

/// What Markdown would read as emphasis or strikethrough inside an address.
const MARKERS: [char; 3] = ['_', '*', '~'];

/// `source` with every unescaped marker inside a bare address escaped. Borrowed when nothing
/// changes.
pub(crate) fn escape_markers_in_addresses(source: &str, options: Options) -> Cow<'_, str> {
    if !autolinks::may_hold(source) || !source.contains(MARKERS) {
        return Cow::Borrowed(source);
    }
    let markers = marker_offsets(source, options);
    if markers.is_empty() {
        return Cow::Borrowed(source);
    }
    let mut escaped = String::with_capacity(source.len() + markers.len());
    let mut copied = 0;
    for at in markers {
        escaped.push_str(&source[copied..at]);
        escaped.push('\\');
        copied = at;
    }
    escaped.push_str(&source[copied..]);
    Cow::Owned(escaped)
}

/// The byte offsets, ascending, of the markers to escape.
fn marker_offsets(source: &str, options: Options) -> Vec<usize> {
    let Regions { texts, closed } = regions(source, options);
    let mut offsets = Vec::new();
    for gap in open_gaps(closed, source.len()) {
        for span in autolinks::split(&source[gap.clone()]) {
            let Span::Address { range, .. } = span else {
                continue;
            };
            let address = gap.start + range.start..gap.start + range.end;
            // Only what the parsed text will hold: not a link reference's definition, say.
            if !texts.iter().any(|text| text.contains(&address.start)) {
                continue;
            }
            for (offset, ch) in source[address.clone()].char_indices() {
                let at = address.start + offset;
                // One the person escaped stays as it is: a second backslash would undo it.
                let marker = MARKERS.contains(&ch);
                if marker && !odd_trailing_backslashes(&source.as_bytes()[..at]) {
                    offsets.push(at);
                }
            }
        }
    }
    offsets
}

/// Where in the source the parsed text lies, and what no address reaches into.
struct Regions {
    /// Each text event's source range.
    texts: Vec<Range<usize>>,
    /// Code, HTML, Markdown links and images, whole, in source order of their starts.
    closed: Vec<Range<usize>>,
}

fn regions(source: &str, options: Options) -> Regions {
    let mut regions = Regions {
        texts: Vec::new(),
        closed: Vec::new(),
    };
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        match event {
            Event::Text(_) => regions.texts.push(range),
            // A start event's range is its whole element.
            Event::Start(
                Tag::Link { .. } | Tag::Image { .. } | Tag::CodeBlock(_) | Tag::HtmlBlock,
            )
            | Event::Code(_)
            | Event::Html(_)
            | Event::InlineHtml(_) => regions.closed.push(range),
            _ => {}
        }
    }
    regions
}

/// The source outside the `closed` ranges, which may nest or overlap.
fn open_gaps(mut closed: Vec<Range<usize>>, len: usize) -> Vec<Range<usize>> {
    closed.sort_by_key(|range| range.start);
    let mut gaps = Vec::new();
    let mut cursor = 0;
    for range in closed {
        if range.start > cursor {
            gaps.push(cursor..range.start);
        }
        cursor = cursor.max(range.end);
    }
    if cursor < len {
        gaps.push(cursor..len);
    }
    gaps
}

#[cfg(test)]
mod tests {
    use super::escape_markers_in_addresses;
    use crate::message_content::preprocess::markdown_options;

    fn escaped(source: &str) -> String {
        escape_markers_in_addresses(source, markdown_options()).into_owned()
    }

    #[test]
    fn markers_inside_an_address_are_escaped_and_those_around_it_are_not() {
        assert_eq!(
            escaped("see https://e.com/__init__.py"),
            r"see https://e.com/\_\_init\_\_.py"
        );
        assert_eq!(escaped("**https://e.com/a_b**"), r"**https://e.com/a\_b**");
        assert_eq!(escaped(r"https://e.com/\_a\_"), r"https://e.com/\_a\_");
    }

    #[test]
    fn code_html_links_and_images_are_left_alone() {
        for source in [
            "`https://e.com/__init__.py`",
            "[x](https://e.com/_a_/b)",
            "<https://e.com/_a_/b>",
            "![alt](https://e.com/_a_.png)",
            "```\nhttps://e.com/_a_/b\n```",
            "<span title=\"https://e.com/_a_\">",
        ] {
            assert_eq!(escaped(source), source);
        }
        // An address stops where code starts.
        assert_eq!(
            escaped("https://e.com/a_b`_c_`"),
            r"https://e.com/a\_b`_c_`"
        );
    }
}
