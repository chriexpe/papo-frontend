//! Offline sample rows adopted from Desktop's showroom; scripts, civil dates and widgets stay native.
//! These immutable rows own no session, timeline window, storage, reading or mutation capability.

use std::sync::Arc;

use imbl::Vector;
use papo_sdk::{Message, Uuid};

use crate::message_content::MessageContent;
use crate::{ReplyOriginal, TimelineItem};

/// An explicit reply in a local sample script, never a backend history claim.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum LocalSampleReply {
    /// No reply preview.
    None,
    /// An earlier line in the same sample script.
    To(Uuid),
    /// The script explicitly depicts a deleted original.
    Deleted,
}

/// One caller-owned local sample line. Its identity and civil day come from the native script.
pub struct LocalSampleLine {
    /// Stable sample UUID, also used by the script's reply references.
    pub id: Uuid,
    /// Local immutable payload; holding it grants no authenticated authority.
    pub message: Arc<Message>,
    /// Caller-supplied civil day as signed days since 1970-01-01.
    pub day: i64,
    /// Explicit sample reply reference.
    pub reply: LocalSampleReply,
}

/// Builds Desktop's existing sample sequence in script order, parsing each body exactly once.
/// Day changes insert separators. Replies resolve only to preceding sample lines; unresolved
/// references remain absent, as in the original showroom. No clock, I/O or session is consulted.
#[must_use]
pub fn local_sample_items(
    lines: impl IntoIterator<Item = LocalSampleLine>,
) -> Vector<Arc<TimelineItem>> {
    let mut held: Vec<(Uuid, Arc<Message>, Arc<MessageContent>)> = Vec::new();
    let mut items = Vector::new();
    let mut day = None;
    for line in lines {
        let content = Arc::new(MessageContent::parse(
            line.message.content.as_deref().unwrap_or_default(),
        ));
        if day != Some(line.day) {
            day = Some(line.day);
            items.push_back(Arc::new(TimelineItem::DateSeparator {
                day: line.day,
                before: line.id,
            }));
        }
        let reply = match line.reply {
            LocalSampleReply::None => None,
            LocalSampleReply::Deleted => Some(ReplyOriginal::Deleted),
            LocalSampleReply::To(original) => {
                held.iter()
                    .find(|(id, _, _)| *id == original)
                    .map(|(id, message, content)| ReplyOriginal::Held {
                        id: *id,
                        message: Arc::clone(message),
                        content: Arc::clone(content),
                    })
            }
        };
        held.push((line.id, Arc::clone(&line.message), Arc::clone(&content)));
        items.push_back(Arc::new(TimelineItem::Message {
            id: line.id,
            message: line.message,
            content,
            reply,
            pending: None,
        }));
    }
    items
}

#[cfg(test)]
mod tests {
    //! Donor behavior keeps sample ordering and shares held reply payloads without a client.

    use super::*;

    fn line(id: u128, day: i64, reply: LocalSampleReply) -> LocalSampleLine {
        LocalSampleLine {
            id: Uuid::from_u128(id),
            message: Arc::new(Message::default()),
            day,
            reply,
        }
    }

    #[test]
    fn day_changes_follow_script_order_and_replies_share_the_prior_original() {
        let rows = local_sample_items([
            line(1, 2, LocalSampleReply::None),
            line(2, 2, LocalSampleReply::To(Uuid::from_u128(1))),
            line(3, 4, LocalSampleReply::Deleted),
        ]);
        assert_eq!(rows.len(), 5);
        assert!(matches!(
            rows[0].as_ref(),
            TimelineItem::DateSeparator { day: 2, .. }
        ));
        assert!(matches!(
            rows[3].as_ref(),
            TimelineItem::DateSeparator { day: 4, .. }
        ));
        let TimelineItem::Message {
            message, content, ..
        } = rows[1].as_ref()
        else {
            panic!("the first sample row follows its date");
        };
        let TimelineItem::Message {
            reply:
                Some(ReplyOriginal::Held {
                    id,
                    message: original,
                    content: parsed,
                }),
            ..
        } = rows[2].as_ref()
        else {
            panic!("the second sample row replies to the first");
        };
        assert_eq!(*id, Uuid::from_u128(1));
        assert!(Arc::ptr_eq(message, original));
        assert!(Arc::ptr_eq(content, parsed));
        assert!(matches!(
            rows[4].as_ref(),
            TimelineItem::Message {
                reply: Some(ReplyOriginal::Deleted),
                pending: None,
                ..
            }
        ));
    }

    #[test]
    fn a_forward_reference_is_not_resolved_or_fetched() {
        let rows = local_sample_items([
            line(1, 0, LocalSampleReply::To(Uuid::from_u128(2))),
            line(2, 0, LocalSampleReply::None),
        ]);
        assert!(matches!(
            rows[1].as_ref(),
            TimelineItem::Message {
                reply: None,
                pending: None,
                ..
            }
        ));
    }
}
