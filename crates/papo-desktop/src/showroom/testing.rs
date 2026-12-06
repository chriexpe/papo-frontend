//! `#testing`: real incidents told in ordinary messages and test notes, so every Markdown form
//! the parser supports shows up where it would: task lists, a table, a quoted log, a nested
//! list, a Rust block, a numbered list with emphasis, strikethrough and nested quotes, a rule,
//! inline code, a spoiler and a labelled link. It also holds the sound check (an audio file)
//! and the recording editor's real 13.8 seconds.

use papo_sdk::Uuid;

use super::assets::{COMPOSE_CALL_BAR, RUNE_RECORDING, SOUND_CHECK};
use super::cast::{BIA, CECILIA, IRIS, NANDO, RAVI, id};
use super::conversation::{Author, Line, Reply, at};
use crate::strings::ShowroomLine as L;

const fn line(n: u128) -> Uuid {
    id(0x4000 + n)
}

/// The Android keyboard checklist.
pub(super) const CHECKLIST: Uuid = line(1);
/// The camera table.
pub(super) const TABLE: Uuid = line(3);
/// The sound check.
pub(super) const SOUND: Uuid = line(8);
/// The Rust block.
pub(super) const CODE: Uuid = line(17);

pub(super) const LINES: [Line; 22] = [
    Line::new(CHECKLIST, Author::Person(IRIS), 2, at(20, 12), L::Testing01),
    Line {
        reply: Reply::To(CHECKLIST),
        ..Line::new(line(2), Author::Person(NANDO), 2, at(20, 15), L::Testing02)
    },
    Line::new(TABLE, Author::Person(RAVI), 1, at(10, 2), L::Testing03),
    Line::new(line(4), Author::Person(RAVI), 1, at(10, 46), L::Testing04),
    Line::new(line(5), Author::Person(NANDO), 1, at(10, 48), L::Testing05),
    Line::new(line(6), Author::Person(RAVI), 1, at(10, 48), L::Testing06),
    Line::new(line(7), Author::Person(NANDO), 1, at(10, 49), L::Testing07),
    Line {
        attachments: &[&SOUND_CHECK],
        ..Line::new(SOUND, Author::Person(RAVI), 1, at(13, 58), L::Testing08)
    },
    Line {
        reply: Reply::To(SOUND),
        ..Line::new(line(9), Author::Person(IRIS), 1, at(14, 0), L::Testing09)
    },
    Line::new(line(10), Author::Person(RAVI), 1, at(14, 1), L::Testing10),
    Line::new(line(11), Author::Person(NANDO), 1, at(14, 3), L::Testing11),
    Line {
        attachments: &[&RUNE_RECORDING],
        ..Line::new(line(12), Author::Person(RAVI), 1, at(14, 4), L::Testing12)
    },
    Line {
        edited: true,
        ..Line::new(line(13), Author::Person(NANDO), 1, at(16, 30), L::Testing13)
    },
    Line {
        attachments: &[&COMPOSE_CALL_BAR],
        ..Line::new(
            line(14),
            Author::Person(CECILIA),
            0,
            at(8, 40),
            L::Testing14,
        )
    },
    Line::new(line(15), Author::Person(RAVI), 0, at(8, 52), L::Testing15),
    Line::new(line(16), Author::Person(IRIS), 0, at(8, 53), L::Testing16),
    Line::new(CODE, Author::Person(NANDO), 0, at(9, 30), L::Testing17),
    Line::new(line(18), Author::Person(IRIS), 0, at(9, 33), L::Testing18),
    Line {
        reply: Reply::To(line(18)),
        ..Line::new(line(19), Author::Person(NANDO), 0, at(9, 34), L::Testing19)
    },
    Line::new(line(20), Author::Person(BIA), 0, at(12, 10), L::Testing20),
    Line::new(line(21), Author::Person(NANDO), 0, at(12, 12), L::Testing21),
    Line::new(
        line(22),
        Author::Person(CECILIA),
        0,
        at(12, 15),
        L::Testing22,
    ),
];
