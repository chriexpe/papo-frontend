//! The showroom's strings (`docs/design.md` §7): the sample Papo server, its channels and roles,
//! and every line its people say, in each language. The catalog entries are `showroom.*`; a
//! line's `{{name}}` places take mention tokens, filled by `showroom`.

use std::fmt::Display;

use super::{I18N, Key, catalog};

/// The showroom's server: "Papo".
pub(crate) fn showroom_server() -> &'static str {
    text!("showroom.server")
}

/// The showroom's channel general: "general".
pub(crate) fn showroom_channel_general() -> &'static str {
    text!("showroom.channel_general")
}

/// The showroom's channel archive: "archive".
pub(crate) fn showroom_channel_archive() -> &'static str {
    text!("showroom.channel_archive")
}

/// The showroom's channel development: "development".
pub(crate) fn showroom_channel_development() -> &'static str {
    text!("showroom.channel_development")
}

/// The showroom's channel testing: "testing".
pub(crate) fn showroom_channel_testing() -> &'static str {
    text!("showroom.channel_testing")
}

/// The showroom's channel sound check: "Sound check".
pub(crate) fn showroom_channel_sound_check() -> &'static str {
    text!("showroom.channel_sound_check")
}

/// The showroom's role archive: "Archive".
pub(crate) fn showroom_role_archive() -> &'static str {
    text!("showroom.role_archive")
}

/// The showroom's role design: "Design".
pub(crate) fn showroom_role_design() -> &'static str {
    text!("showroom.role_design")
}

/// The showroom's role development: "Development".
pub(crate) fn showroom_role_development() -> &'static str {
    text!("showroom.role_development")
}

/// The showroom's role testing: "Testing".
pub(crate) fn showroom_role_testing() -> &'static str {
    text!("showroom.role_testing")
}

/// The showroom's app name: "Papo Notes".
pub(crate) fn showroom_app_name() -> &'static str {
    text!("showroom.app_name")
}

/// The showroom's example label: "Example conversation".
pub(crate) fn showroom_example_label() -> &'static str {
    text!("showroom.example_label")
}

/// The showroom's example tag: "Example".
pub(crate) fn showroom_example_tag() -> &'static str {
    text!("showroom.example_tag")
}

/// The showroom's notification label: "Example notification".
pub(crate) fn showroom_notification_label() -> &'static str {
    text!("showroom.notification_label")
}

/// The showroom's notification note: "An example: your system draws the real one its own way.".
pub(crate) fn showroom_notification_note() -> &'static str {
    text!("showroom.notification_note")
}

/// The showroom's role example: "Names with this role look like this.".
pub(crate) fn showroom_role_example() -> &'static str {
    text!("showroom.role_example")
}

/// Declares [`ShowroomLine`] and [`showroom_line`] from one list, so each line's catalog key is
/// checked when the crate builds.
macro_rules! showroom_lines {
    ($($variant:ident => $key:literal,)+) => {
        /// A line of the showroom's conversations, by channel and place.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub(crate) enum ShowroomLine {
            $(
                #[doc = $key]
                $variant,
            )+
        }

        /// Line `line` in the current language, its `{{name}}` places filled from `mentions`.
        pub(crate) fn showroom_line(line: ShowroomLine, mentions: &[(&str, &dyn Display)]) -> String {
            match line {
                $(ShowroomLine::$variant => {
                    const KEY: Key = Key::named(catalog::KEYS, $key);
                    I18N.format(KEY, mentions)
                })+
            }
        }
    };
}

showroom_lines! {
    General01 => "showroom.general.01",
    General02 => "showroom.general.02",
    General03 => "showroom.general.03",
    General04 => "showroom.general.04",
    General05 => "showroom.general.05",
    General06 => "showroom.general.06",
    General07 => "showroom.general.07",
    General08 => "showroom.general.08",
    General09 => "showroom.general.09",
    General11 => "showroom.general.11",
    General12 => "showroom.general.12",
    General13 => "showroom.general.13",
    General14 => "showroom.general.14",
    General15 => "showroom.general.15",
    General16 => "showroom.general.16",
    General17 => "showroom.general.17",
    General18 => "showroom.general.18",
    Archive01 => "showroom.archive.01",
    Archive02 => "showroom.archive.02",
    Archive03 => "showroom.archive.03",
    Archive04 => "showroom.archive.04",
    Archive05 => "showroom.archive.05",
    Archive06 => "showroom.archive.06",
    Archive07 => "showroom.archive.07",
    Archive08 => "showroom.archive.08",
    Archive09 => "showroom.archive.09",
    Archive10 => "showroom.archive.10",
    Archive11 => "showroom.archive.11",
    Archive12 => "showroom.archive.12",
    Archive13 => "showroom.archive.13",
    Archive14 => "showroom.archive.14",
    Archive15 => "showroom.archive.15",
    Archive16 => "showroom.archive.16",
    Archive17 => "showroom.archive.17",
    Archive18 => "showroom.archive.18",
    Archive19 => "showroom.archive.19",
    Archive20 => "showroom.archive.20",
    Archive21 => "showroom.archive.21",
    Archive22 => "showroom.archive.22",
    Archive23 => "showroom.archive.23",
    Archive24 => "showroom.archive.24",
    Archive25 => "showroom.archive.25",
    Archive26 => "showroom.archive.26",
    Archive27 => "showroom.archive.27",
    Archive28 => "showroom.archive.28",
    Archive29 => "showroom.archive.29",
    Development01 => "showroom.development.01",
    Development02 => "showroom.development.02",
    Development03 => "showroom.development.03",
    Development04 => "showroom.development.04",
    Development05 => "showroom.development.05",
    Development06 => "showroom.development.06",
    Development07 => "showroom.development.07",
    Development08 => "showroom.development.08",
    Development09 => "showroom.development.09",
    Development10 => "showroom.development.10",
    Development11 => "showroom.development.11",
    Development12 => "showroom.development.12",
    Development13 => "showroom.development.13",
    Testing01 => "showroom.testing.01",
    Testing02 => "showroom.testing.02",
    Testing03 => "showroom.testing.03",
    Testing04 => "showroom.testing.04",
    Testing05 => "showroom.testing.05",
    Testing06 => "showroom.testing.06",
    Testing07 => "showroom.testing.07",
    Testing08 => "showroom.testing.08",
    Testing09 => "showroom.testing.09",
    Testing10 => "showroom.testing.10",
    Testing11 => "showroom.testing.11",
    Testing12 => "showroom.testing.12",
    Testing13 => "showroom.testing.13",
    Testing14 => "showroom.testing.14",
    Testing15 => "showroom.testing.15",
    Testing16 => "showroom.testing.16",
    Testing17 => "showroom.testing.17",
    Testing18 => "showroom.testing.18",
    Testing19 => "showroom.testing.19",
    Testing20 => "showroom.testing.20",
    Testing21 => "showroom.testing.21",
    Testing22 => "showroom.testing.22",
}
