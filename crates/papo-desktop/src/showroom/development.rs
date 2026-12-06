//! `#development`: the decisions behind the desktop rewrite and the shared SDK, with the
//! project's real repositories as text-only link cards, a card with a picture for Embed size, and
//! a reply to a video of the current desktop.

use papo_sdk::Uuid;

use super::assets::{DESKTOP_IN_MOTION, RUNE_APPEARANCE_STEP};
use super::cast::{BIA, CECILIA, DANI, IRIS, NANDO, RAVI, id};
use super::conversation::{Author, Card, Line, Reply, at};
use crate::strings::ShowroomLine as L;

const fn line(n: u128) -> Uuid {
    id(0x3000 + n)
}

/// The text-only card of the frontend repository.
pub(super) const REPOSITORY: Uuid = line(9);
/// The card with a picture.
pub(super) const PICTURE_CARD: Uuid = line(11);

/// GitHub's own preview of the frontend repository, which has no description.
const FRONTEND: Card = Card {
    id: id(0x3101),
    url: "https://github.com/chriexpe/papo-frontend",
    site: "GitHub",
    title: "GitHub - chriexpe/papo-frontend",
    description: "Contribute to chriexpe/papo-frontend development by creating an account on GitHub.",
    picture: None,
};

/// GitHub's own preview of the backend repository, with its description.
const BACKEND: Card = Card {
    id: id(0x3102),
    url: "https://github.com/Papo-Chat/papo-backend",
    site: "GitHub",
    title: "GitHub - Papo-Chat/papo-backend",
    description: "O backend oficial da aplicação Web Papo (Chat de texto/voz/vídeo), uma aplicação \
                  self-hosted, open-source, deliberadamente simples.",
    picture: None,
};

/// The design reference, at a sample address (it has no public one): its picture is the current
/// desktop's Appearance step.
const DESIGN_REFERENCE: Card = Card {
    id: id(0x3103),
    url: "https://design.papo.invalid/reference",
    site: "Papo",
    title: "Papo design reference",
    description: "Tokens, components and the rules behind them.",
    picture: Some(&RUNE_APPEARANCE_STEP),
};

pub(super) const LINES: [Line; 13] = [
    Line::new(
        line(1),
        Author::Person(NANDO),
        1,
        at(15, 3),
        L::Development01,
    ),
    Line::new(line(2), Author::Person(BIA), 1, at(15, 5), L::Development02),
    Line::new(
        line(3),
        Author::Person(NANDO),
        1,
        at(15, 5),
        L::Development03,
    ),
    Line::new(
        line(4),
        Author::Person(CECILIA),
        1,
        at(16, 40),
        L::Development04,
    ),
    Line::new(
        line(5),
        Author::Person(NANDO),
        1,
        at(16, 41),
        L::Development05,
    ),
    Line::new(
        line(6),
        Author::Person(IRIS),
        1,
        at(17, 12),
        L::Development06,
    ),
    Line::new(
        line(7),
        Author::Person(NANDO),
        1,
        at(17, 14),
        L::Development07,
    ),
    Line {
        reply: Reply::To(line(7)),
        ..Line::new(
            line(8),
            Author::Person(CECILIA),
            1,
            at(17, 15),
            L::Development08,
        )
    },
    Line {
        cards: &[FRONTEND],
        ..Line::new(
            REPOSITORY,
            Author::Person(NANDO),
            0,
            at(10, 40),
            L::Development09,
        )
    },
    Line {
        cards: &[BACKEND],
        ..Line::new(
            line(10),
            Author::Person(CECILIA),
            0,
            at(10, 41),
            L::Development10,
        )
    },
    Line {
        cards: &[DESIGN_REFERENCE],
        ..Line::new(
            PICTURE_CARD,
            Author::Person(BIA),
            0,
            at(11, 2),
            L::Development11,
        )
    },
    Line {
        attachments: &[&DESKTOP_IN_MOTION],
        ..Line::new(
            line(12),
            Author::Person(RAVI),
            0,
            at(11, 30),
            L::Development12,
        )
    },
    Line {
        reply: Reply::To(line(12)),
        ..Line::new(
            line(13),
            Author::Person(DANI),
            0,
            at(11, 31),
            L::Development13,
        )
    },
];
