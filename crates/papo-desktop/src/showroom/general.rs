//! `#general`: the conversation the showroom opens on. Its last eight lines are the landing scene
//! and every Appearance preview: two same-minute groups, a mention of someone else, Dani's own
//! message, a reply to Dani, a mention of Dani and reactions, one of them Dani's. Earlier lines,
//! a scroll up, add the APP badge, `@everyone`, grouping across minutes and a reply to a
//! deleted message.

use papo_sdk::Uuid;

use super::cast::{BIA, CECILIA, DANI, IRIS, NANDO, RAVI, id};
use super::conversation::{Author, Line, Reaction, Reply, at};
use crate::strings::ShowroomLine as L;

const fn line(n: u128) -> Uuid {
    id(0x1000 + n)
}

/// Ravi's question that opens the day.
const G01: Uuid = line(1);
/// Íris's two grouped answers.
const G02: Uuid = line(2);
const G03: Uuid = line(3);
const G04: Uuid = line(4);
const G05: Uuid = line(5);
/// `@everyone`.
pub(super) const G06: Uuid = line(6);
const G07: Uuid = line(7);
/// A reply to a message deleted since.
pub(super) const G08: Uuid = line(8);
const G09: Uuid = line(9);
/// The landing scene's first line.
pub(super) const G11: Uuid = line(11);
/// A mention of someone else (Íris).
pub(super) const G12: Uuid = line(12);
pub(super) const G13: Uuid = line(13);
const G14: Uuid = line(14);
/// Dani's own message.
pub(super) const G15: Uuid = line(15);
/// A reply to Dani.
pub(super) const G16: Uuid = line(16);
/// A mention of Dani.
pub(super) const G17: Uuid = line(17);
/// The last line, with reactions (one of them Dani's).
pub(super) const G18: Uuid = line(18);

/// The landing scene: the lines every Appearance preview shows.
pub(super) const LANDING: [Uuid; 8] = [G11, G12, G13, G14, G15, G16, G17, G18];

pub(super) const LINES: [Line; 17] = [
    Line::new(G01, Author::Person(RAVI), 0, at(13, 2), L::General01),
    Line::new(G02, Author::Person(IRIS), 0, at(13, 4), L::General02),
    Line::new(G03, Author::Person(IRIS), 0, at(13, 4), L::General03),
    Line::new(G04, Author::Person(NANDO), 0, at(13, 6), L::General04),
    Line::new(G05, Author::App, 0, at(13, 30), L::General05),
    Line::new(G06, Author::Person(CECILIA), 0, at(13, 41), L::General06),
    Line::new(G07, Author::Person(BIA), 0, at(13, 50), L::General07),
    Line {
        reply: Reply::Deleted,
        ..Line::new(G08, Author::Person(NANDO), 0, at(13, 58), L::General08)
    },
    Line::new(G09, Author::Person(IRIS), 0, at(14, 10), L::General09),
    Line::new(G11, Author::Person(CECILIA), 0, at(14, 21), L::General11),
    Line::new(G12, Author::Person(CECILIA), 0, at(14, 21), L::General12),
    Line {
        reactions: &[Reaction {
            emoji: "😂",
            count: 2,
            mine: false,
        }],
        ..Line::new(G13, Author::Person(NANDO), 0, at(14, 22), L::General13)
    },
    Line::new(G14, Author::Person(BIA), 0, at(14, 24), L::General14),
    Line::new(G15, Author::Person(DANI), 0, at(14, 25), L::General15),
    Line {
        reply: Reply::To(G15),
        ..Line::new(G16, Author::Person(BIA), 0, at(14, 25), L::General16)
    },
    Line::new(G17, Author::Person(NANDO), 0, at(14, 26), L::General17),
    Line {
        reactions: &[
            Reaction {
                emoji: "👀",
                count: 3,
                mine: true,
            },
            Reaction {
                emoji: "😄",
                count: 2,
                mine: false,
            },
        ],
        ..Line::new(G18, Author::Person(NANDO), 0, at(14, 26), L::General18)
    },
];
