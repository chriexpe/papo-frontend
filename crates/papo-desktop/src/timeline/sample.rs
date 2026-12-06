//! Sample rows (`crate::showroom`): messages of a sample timeline drawn by the conversation's own
//! row (`message_row`) and date separators, in one plain column rather than the virtual list, for
//! the few rows a preview or the showroom holds. Grouping follows the rows shown: a picked row
//! groups with the picked row above it, as it would in a conversation of only those.
//!
//! Pure, like the timeline's view. A sample timeline's key names an account no session has, so
//! the reports its rows send (layout, presses) find no timeline in the shell and do nothing; the
//! surfaces that show sample rows also make them inert.

use papo_sdk::{Message, Uuid};
use papo_sdk_ui::TimelineItem;
use rune::{El, col};

use super::OpenTimeline;
use super::message_row::message_row;
use super::row_parts::{Origin, RowMessage};
use super::view::{Style, TimelineHost, date_row};

/// Which rows of a sample timeline to draw.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pick<'a> {
    /// Every message and date separator, in order.
    All,
    /// These messages only, in the timeline's order, without separators.
    Only(&'a [Uuid]),
}

/// The rows `pick` chooses from sample timeline `open`, as `style` draws them.
pub(crate) fn rows<S: TimelineHost>(open: &OpenTimeline, pick: Pick<'_>, style: &Style) -> El {
    let mut previous: Option<&Message> = None;
    let mut rows = Vec::new();
    for item in &open.items {
        match item.as_ref() {
            TimelineItem::Message {
                id,
                message,
                content,
                reply,
                pending,
            } => {
                if let Pick::Only(ids) = pick
                    && !ids.contains(id)
                {
                    continue;
                }
                let row = RowMessage {
                    id: *id,
                    message,
                    content,
                    reply: reply.as_ref(),
                    origin: Origin::History(pending.as_deref()),
                };
                rows.push(message_row::<S>(open, &row, previous, style));
                previous = Some(message);
            }
            TimelineItem::DateSeparator { day, before } if matches!(pick, Pick::All) => {
                rows.push(date_row(*day, *before, style));
                // A new day starts a new group.
                previous = None;
            }
            _ => {}
        }
    }
    col().w_full().children(rows)
}
