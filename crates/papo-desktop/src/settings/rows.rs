//! What each settings page holds (`docs/design.md` §8, Rows): its groups of
//! rows, each a title, an optional summary and its control, built from the
//! current settings. The pages draw these, and the search reads the same
//! rows, so a row is described once. Each nav page's rows are its own
//! module's (`account`, `appearance`, `conversations`, `notifications`,
//! `voice`, `general`, `diagnostics`).
//!
//! Owns the description's shape and which module describes a page. Drawing
//! is `controls`'; what a change does is the shell's (`shell/settings.rs`).

use std::collections::BTreeSet;

use crate::appearance::Appearance;
use crate::appearance::presets::Direction;
use crate::conversation_settings::ConversationSettings;
use crate::design::Accent;
use crate::general_settings::GeneralSettings;
use crate::strings;
use account::AccountFacts;

use super::{PageId, RowId};

pub(crate) mod account;
mod appearance;
mod conversations;
mod diagnostics;
mod general;
mod machine_facts;
pub(crate) use machine_facts::{AtLoginNote, DiagnosticsFacts, SystemFacts};
mod notifications;
mod people_list;
pub(crate) mod server;
pub(crate) mod server_channels;
pub(crate) mod server_emoji;
pub(crate) use server_emoji::{EmojiCell, EmojiForm, FormNote};
pub(crate) mod server_audit;
pub(crate) mod server_pages;
pub(crate) mod server_people;
pub(crate) mod server_roles;
pub(crate) mod server_webhooks;
mod voice;
mod voice_input;

pub(crate) use appearance::{
    accent_name, appearance_summary, density_name, direction_name, slider_value, theme_name,
};
pub(crate) use conversations::{
    HIGHLIGHT_HUES, compact_videos_name, compact_videos_sub, conversations_summary,
    keep_playing_name, size_name,
};
pub(crate) use general::{general_summary, language_name};
pub(crate) use notifications::notifications_summary;
pub(crate) use voice::{
    AnywhereFacts, CameraPreview, Meter, VoiceFacts, call_controls_name, device_kind, device_name,
    leaving_name, noise_level_name, voice_summary, volume_percent,
};
pub(crate) use voice_input::{input_mode_name, release_delay_ms, sensitivity_dbov};

/// A group of rows: one block of tiles, with an optional title.
pub(crate) struct Group {
    pub(crate) title: Option<String>,
    pub(crate) rows: Vec<Row>,
}

/// One setting.
pub(crate) struct Row {
    pub(crate) id: RowId,
    pub(crate) title: String,
    pub(crate) sub: Option<String>,
    pub(crate) kind: Kind,
}

/// A row's control (§8's row kinds that Appearance uses).
pub(crate) enum Kind {
    /// Flips at once.
    Switch(bool),
    /// A menu under the row; its current value shown.
    Choice(String),
    /// Opens a sub-page; its current value shown.
    SubPage(PageId, String),
    /// The accent swatches.
    Accents(Accent),
    /// A slider over a range; the value as shown.
    Slider(Slider),
    /// The background colour field with its tools and presets.
    ColourField,
    /// Shape and type's three starting points.
    Directions(Option<Direction>),
    /// Hue swatches (Message highlights), the chosen hue in OKLCH degrees.
    Hues(f32),
    /// A field that adds a trusted domain, with its Add button.
    DomainField,
    /// A list item with Remove: what it removes.
    Remove(String),
    /// A player site (Embedded players): Clear data while it has data, Remove while it is
    /// allowed.
    Site(SiteRow),
    /// A line of text with no control (an empty list's).
    Note,
    /// Text, edited in place (§8: Cancel and Save, a count, Enter and
    /// Escape): its saved value, what shows without one, its longest, and
    /// whether it can be edited yet (the profile has been read back).
    Text {
        value: Option<String>,
        placeholder: String,
        most: usize,
        editable: bool,
    },
    /// A blocked person, with Unblock: their name.
    Unblock(String),
    /// Change password's form.
    PasswordForm,
    /// Facts with no control: the title and summary say it all.
    Info,
    /// A list item that opens `page` (a channel), its value before ›, and ↑ ↓ among its
    /// siblings where it can move.
    Ordered {
        page: PageId,
        value: String,
        up: bool,
        down: bool,
    },
    /// A value shown at the row's end, with no control.
    Value(String),
    /// Runs at once.
    Action,
    /// Level (Voice and video): the meter, with Test microphone or Stop the test, and the
    /// sensitivity's mark on it while one is set by hand (dBov).
    Meter(Meter, Option<i8>),
    /// A key (Push to talk key): the key, or what to do while none is set, with ›; while it
    /// listens, the prompt.
    Key { value: String, listening: bool },
    /// Voice and video's preview of what others see, with Test camera or Stop the test.
    CameraPreview(CameraPreview),
    /// Opens something outside the panel (Channel notifications: the
    /// server card), drawn as a sub-page row is, with ›.
    Opens,
    /// A folder, shown under the title, with Change at the row's end (Save media to).
    Folder,
    /// A profile picture (Photo, Banner): its picture at the row's end and a
    /// menu with Change, and Remove for a banner that is set.
    Picture(crate::image_editor::state::Use),
    /// Loses something, so it asks inside the row first: the question and
    /// its red confirmation; `asking` while it does, `busy` while it runs.
    Destructive {
        question: String,
        confirm: String,
        asking: bool,
        busy: bool,
    },
    /// A role in the Roles list: its colour's dot and its count before ›, which opens it.
    RoleItem {
        page: PageId,
        colour: Option<String>,
        count: String,
    },
    /// A role's colour: the swatches.
    RoleColour {
        role: papo_sdk::Uuid,
        colour: Option<String>,
        /// The swatches can be pressed: the role can change and no call runs.
        usable: bool,
    },
    /// A role's colour on its disc.
    RoleColourDisc {
        role: papo_sdk::Uuid,
        colour: crate::design::BackgroundColour,
    },
    /// A person, by name and @username, with a button.
    Person(PersonButton),
    /// Add emoji's form: the picture slot, the name field (the panel's) and Add.
    EmojiForm(EmojiForm),
    /// The Audit log's filter chips, and whether a person is searched for.
    AuditChips(server_audit::AuditChips),
    /// One Audit log entry: its family's icon, its sentence and its time.
    AuditLine(server_audit::AuditLine),
    /// The server's custom emoji as tiles, each with its image and name, and a × that asks.
    EmojiGrid(Vec<EmojiCell>),
    /// The people search: its placeholder.
    Search(String),
    /// A value to copy (a webhook's address or token), shown whole, with Copy.
    Copyable(server_webhooks::CopyValue),
}

/// A person row's button: its label and what a screen reader hears; a ban asks inside the row
/// first (`asking`), then waits while it runs (`busy`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PersonButton {
    pub(crate) label: String,
    pub(crate) spoken: String,
    /// The question the row asks first, for an action that signs someone out.
    pub(crate) question: Option<String>,
    pub(crate) asking: bool,
    pub(crate) busy: bool,
    /// It can be pressed: no other call runs.
    pub(crate) usable: bool,
}

/// A player site's row (Embedded players): whose, and which of its buttons show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SiteRow {
    pub(crate) provider: papo_sdk_ui::PlayerProvider,
    /// Clear data: the site has data stored.
    pub(crate) clear: bool,
    /// Remove: the site is allowed.
    pub(crate) remove: bool,
}

/// A slider's value, range and look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slider {
    pub(crate) value: f32,
    pub(crate) min: f32,
    pub(crate) max: f32,
    /// What one arrow key moves it by.
    pub(crate) step: f32,
    /// What its track shows.
    pub(crate) track: Track,
    /// Its row's summary shows under the title (Output volume's); other sliders keep theirs
    /// for the search alone.
    pub(crate) says_sub: bool,
}

/// What a slider's track draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Track {
    /// Colour strength (§4): from neutral grey to the colour.
    Strength,
    /// A plain track in the hover colour.
    Plain,
    /// Grain (§4): from clean to coarse, the thumb showing the grain.
    Grain,
}

/// What the rows are built from.
pub(crate) struct Context<'a> {
    pub(crate) appearance: &'a Appearance,
    pub(crate) conversations: &'a ConversationSettings,
    pub(crate) general: &'a GeneralSettings,
    pub(crate) trusted: &'a BTreeSet<String>,
    /// Embedded players' switch and allowed sites.
    pub(crate) players: &'a crate::embedded_players::PlayerSettings,
    /// The player sites with data stored.
    pub(crate) sites_with_data: &'a BTreeSet<papo_sdk_ui::PlayerProvider>,
    pub(crate) diagnostics: &'a DiagnosticsFacts,
    /// The panel's account; none when no account is signed in.
    pub(crate) account: Option<&'a AccountFacts>,
    pub(crate) system_dark: bool,
    /// Whether "Use the system font" can work: the desktop names one.
    pub(crate) system_font_known: bool,
    /// Whether the system asks for reduced motion (Animate GIFs' default).
    pub(crate) reduced_motion: bool,
    /// The panel's account's own photo and banner, once fetched.
    pub(crate) pictures: Option<&'a crate::shell::Pictures>,
    /// General › System's facts from outside the settings files.
    pub(crate) system: SystemFacts,
    /// Voice and video's settings and facts.
    pub(crate) voice: VoiceFacts<'a>,
    /// Server settings' server, while the panel shows server settings.
    pub(crate) server: Option<&'a server::ServerFacts>,
}

/// Page `page` as the first-run Appearance step shows it (`docs/design.md` §7): Appearance with
/// General's Language before its own groups ("Language comes first"); its sub-pages as they are.
pub(crate) fn first_run_page(page: PageId, cx: &Context<'_>) -> Vec<Group> {
    let groups = self::page(page, cx);
    if page != PageId::Appearance {
        return groups;
    }
    general::general(cx)
        .into_iter()
        .take(1)
        .chain(groups)
        .collect()
}

/// The groups of `page`.
pub(crate) fn page(page: PageId, cx: &Context<'_>) -> Vec<Group> {
    match page {
        PageId::Profile | PageId::Privacy | PageId::Blocked | PageId::Password => {
            account::of(page, cx)
        }
        PageId::Appearance => appearance::appearance(cx),
        PageId::Background => appearance::background(cx),
        PageId::Shape => appearance::shape(cx),
        PageId::Conversations => conversations::conversations(cx),
        PageId::Highlights => conversations::highlights(cx),
        PageId::Notifications => notifications::notifications(cx),
        PageId::Voice => voice::voice(cx),
        PageId::General => general::general(cx),
        PageId::Trusted => general::trusted(cx),
        PageId::Players => general::players(cx),
        PageId::Diagnostics => diagnostics::diagnostics(cx),
        PageId::ServerOverview
        | PageId::ServerPassword
        | PageId::ServerChannels
        | PageId::ServerNewChannel
        | PageId::ServerChannel(_)
        | PageId::ServerRoles
        | PageId::ServerRole(_)
        | PageId::ServerRolePeople(_)
        | PageId::ServerRoleColour(_)
        | PageId::ServerPeople
        | PageId::ServerEmoji
        | PageId::ServerWebhooks
        | PageId::ServerNewWebhook
        | PageId::ServerWebhook(_)
        | PageId::ServerAudit => server::of(page, cx),
    }
}

/// A page's title.
pub(crate) fn page_title(page: PageId) -> &'static str {
    match page {
        PageId::Profile => strings::settings_profile(),
        PageId::Privacy => strings::settings_privacy(),
        PageId::Blocked => strings::settings_blocked(),
        PageId::Password => strings::settings_password(),
        PageId::Appearance => strings::settings_appearance(),
        PageId::Background => strings::settings_background(),
        PageId::Shape => strings::settings_shape(),
        PageId::Conversations => strings::settings_conversations(),
        PageId::Highlights => strings::settings_highlights(),
        PageId::Notifications => strings::settings_notifications(),
        PageId::Voice => strings::settings_voice(),
        PageId::General => strings::settings_general(),
        PageId::Trusted => strings::settings_trusted(),
        PageId::Players => strings::settings_players(),
        PageId::Diagnostics => strings::settings_diagnostics(),
        PageId::ServerOverview => strings::server_overview(),
        PageId::ServerPassword => strings::server_settings_password(),
        PageId::ServerChannels => strings::server_channels(),
        PageId::ServerNewChannel => strings::server_new_channel(),
        PageId::ServerChannel(_) => strings::server_channel(),
        PageId::ServerRoles => strings::server_roles(),
        PageId::ServerRole(_) => strings::server_role(),
        PageId::ServerRolePeople(_) => strings::server_role_people(),
        PageId::ServerRoleColour(_) => strings::server_colour_custom(),
        PageId::ServerPeople => strings::server_people_page(),
        PageId::ServerEmoji => strings::server_emoji(),
        PageId::ServerWebhooks => strings::server_webhooks(),
        PageId::ServerNewWebhook => strings::server_new_webhook(),
        PageId::ServerWebhook(_) => strings::server_webhook(),
        PageId::ServerAudit => strings::server_audit(),
    }
}

/// What a search can match in `row`: its title, summary and value.
pub(crate) fn searchable(row: &Row) -> Vec<String> {
    let mut words = vec![row.title.clone()];
    words.extend(row.sub.clone());
    match &row.kind {
        Kind::Choice(value)
        | Kind::SubPage(_, value)
        | Kind::Value(value)
        | Kind::Ordered { value, .. }
        | Kind::Key { value, .. } => {
            words.push(value.clone());
        }
        Kind::Text { value, .. } => words.extend(value.clone()),
        Kind::Accents(accent) => words.push(accent_name(*accent).to_owned()),
        Kind::Directions(direction) => {
            words.extend(direction.map(|direction| direction_name(direction).to_owned()));
        }
        Kind::Slider(slider) => words.push(slider_value(row.id, slider.value)),
        Kind::Switch(_)
        | Kind::ColourField
        | Kind::Hues(_)
        | Kind::DomainField
        | Kind::Remove(_)
        | Kind::Site(_)
        | Kind::Note
        | Kind::Unblock(_)
        | Kind::PasswordForm
        | Kind::Info
        | Kind::Meter(..)
        | Kind::CameraPreview(_)
        | Kind::Action
        | Kind::Opens
        | Kind::Folder
        | Kind::Picture(_)
        | Kind::Destructive { .. }
        | Kind::RoleColourDisc { .. }
        | Kind::Person(_)
        | Kind::EmojiForm(_)
        | Kind::Copyable(_)
        | Kind::AuditChips(_)
        | Kind::AuditLine(_)
        | Kind::Search(_) => {}
        // The grid is found by the emoji's names.
        Kind::EmojiGrid(cells) => words.extend(cells.iter().map(|cell| cell.name.clone())),
        Kind::RoleItem { count, .. } => words.push(count.clone()),
        Kind::RoleColour { colour, .. } => {
            words.push(super::role_colour::colour_name(colour.as_deref()));
        }
    }
    words
}
