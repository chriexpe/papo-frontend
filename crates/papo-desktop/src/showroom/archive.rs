//! `#archive`: Papo's visual history, told through the real screenshots and recordings of its
//! development (`assets`): the egui Android build and its keyboard, the first Windows attempts,
//! one interface on three systems, the minimized call and its fix, the plugin tests, the rewrites and where they ended, and a small animation and two
//! files. It carries the showroom's pictures in every shape: portrait, landscape, a small one, an
//! album past four, a GIF, a video and file cards.

use papo_sdk::Uuid;

use super::assets::{
    ANDROID_KEYBOARD, ANDROID_PLUGIN_INLINE, ANDROID_PLUGIN_OVERLAY, COMPOSE_SPACING,
    DEMO_ANIMATION, DESIGN_NOTES, EGUI_APPEARANCE, EGUI_CALL_WINDOW, EGUI_DEMO_MODE,
    EGUI_SERVER_CARD, EGUI_WINDOWS, ICONS_ARCHIVE, MEMORY, PIP_FIXED, PLATFORM_LINUX,
    PLATFORM_MACOS, PLATFORM_WINDOWS, PLUGIN_SMOKE, PLUGIN_TINYGO, RUNE_CURRENT,
    RUNE_DELETE_CONFIRM, RUNE_SPIKE, WINDOWS_OPENGL_ERROR,
};
use super::cast::{BIA, CECILIA, DANI, IRIS, NANDO, RAVI, id};
use super::conversation::{Author, Line, Reply, at};
use crate::strings::ShowroomLine as L;

const fn line(n: u128) -> Uuid {
    id(0x2000 + n)
}

/// A portrait screenshot (the egui Android build).
pub(super) const PORTRAIT: Uuid = line(1);
/// A landscape screenshot (egui on Windows).
pub(super) const LANDSCAPE: Uuid = line(7);
/// The album of five (four shown, "+1").
pub(super) const ALBUM: Uuid = line(17);
/// The GIF.
pub(super) const ANIMATION: Uuid = line(23);
/// The video.
pub(super) const VIDEO: Uuid = line(15);

pub(super) const LINES: [Line; 29] = [
    Line {
        attachments: &[&ANDROID_PLUGIN_INLINE],
        ..Line::new(PORTRAIT, Author::Person(IRIS), 3, at(21, 40), L::Archive01)
    },
    Line::new(line(2), Author::Person(NANDO), 3, at(21, 42), L::Archive02),
    Line {
        attachments: &[&ANDROID_KEYBOARD],
        ..Line::new(line(3), Author::Person(IRIS), 3, at(21, 43), L::Archive03)
    },
    Line::new(line(4), Author::Person(NANDO), 3, at(21, 45), L::Archive04),
    Line {
        attachments: &[&WINDOWS_OPENGL_ERROR],
        ..Line::new(
            line(5),
            Author::Person(CECILIA),
            2,
            at(16, 58),
            L::Archive05,
        )
    },
    Line::new(line(6), Author::Person(NANDO), 2, at(17, 1), L::Archive06),
    Line {
        attachments: &[&EGUI_WINDOWS],
        ..Line::new(
            LANDSCAPE,
            Author::Person(CECILIA),
            2,
            at(18, 45),
            L::Archive07,
        )
    },
    Line {
        attachments: &[&PLATFORM_LINUX, &PLATFORM_WINDOWS, &PLATFORM_MACOS],
        ..Line::new(
            line(27),
            Author::Person(CECILIA),
            2,
            at(18, 47),
            L::Archive27,
        )
    },
    Line::new(line(28), Author::Person(NANDO), 2, at(18, 49), L::Archive28),
    Line::new(line(8), Author::Person(BIA), 2, at(18, 52), L::Archive08),
    Line::new(line(9), Author::Person(NANDO), 2, at(18, 53), L::Archive09),
    Line {
        attachments: &[&EGUI_CALL_WINDOW],
        ..Line::new(line(10), Author::Person(RAVI), 2, at(19, 20), L::Archive10)
    },
    Line::new(line(11), Author::Person(IRIS), 2, at(19, 21), L::Archive11),
    Line::new(line(12), Author::Person(RAVI), 2, at(19, 24), L::Archive12),
    Line::new(line(13), Author::Person(NANDO), 2, at(19, 24), L::Archive13),
    Line {
        attachments: &[&PIP_FIXED],
        ..Line::new(line(29), Author::Person(RAVI), 2, at(22, 10), L::Archive29)
    },
    Line {
        attachments: &[&ANDROID_PLUGIN_OVERLAY, &PLUGIN_TINYGO],
        ..Line::new(
            line(14),
            Author::Person(CECILIA),
            1,
            at(11, 30),
            L::Archive14,
        )
    },
    Line {
        attachments: &[&PLUGIN_SMOKE],
        ..Line::new(VIDEO, Author::Person(RAVI), 1, at(11, 34), L::Archive15)
    },
    Line {
        attachments: &[&MEMORY],
        ..Line::new(line(16), Author::Person(NANDO), 1, at(11, 52), L::Archive16)
    },
    Line {
        attachments: &[
            &EGUI_SERVER_CARD,
            &EGUI_APPEARANCE,
            &EGUI_DEMO_MODE,
            &RUNE_SPIKE,
            &RUNE_DELETE_CONFIRM,
        ],
        ..Line::new(ALBUM, Author::Person(BIA), 0, at(9, 12), L::Archive17)
    },
    Line::new(
        line(18),
        Author::Person(CECILIA),
        0,
        at(9, 15),
        L::Archive18,
    ),
    Line::new(line(19), Author::Person(NANDO), 0, at(9, 16), L::Archive19),
    Line {
        attachments: &[&RUNE_CURRENT],
        ..Line::new(line(20), Author::Person(BIA), 0, at(9, 20), L::Archive20)
    },
    Line {
        attachments: &[&COMPOSE_SPACING],
        ..Line::new(line(21), Author::Person(IRIS), 0, at(9, 22), L::Archive21)
    },
    Line {
        reply: Reply::To(line(21)),
        ..Line::new(line(22), Author::Person(DANI), 0, at(9, 25), L::Archive22)
    },
    Line {
        attachments: &[&DEMO_ANIMATION],
        ..Line::new(ANIMATION, Author::Person(BIA), 0, at(10, 2), L::Archive23)
    },
    Line {
        attachments: &[&ICONS_ARCHIVE],
        ..Line::new(line(24), Author::Person(NANDO), 0, at(10, 5), L::Archive24)
    },
    Line {
        attachments: &[&DESIGN_NOTES],
        ..Line::new(
            line(25),
            Author::Person(CECILIA),
            0,
            at(10, 7),
            L::Archive25,
        )
    },
    Line::new(line(26), Author::Person(DANI), 0, at(10, 9), L::Archive26),
];
