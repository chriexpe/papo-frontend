//! The settings panel (`docs/design.md` §8): grown from the account pill's
//! ⚙ (or Ctrl+,), a nav of pages with one-line summaries, search across
//! every row, sub-pages with ←, and rows that save as they change. The
//! account's pages are Profile and Privacy and security; the App pages are
//! Appearance, Conversations, Notifications, Voice and video, General (each
//! with its sub-pages) and Diagnostics.
//!
//! Owns the panel's own state: the page shown, the search, a slider or the
//! colour field's value while it is dragged, the row whose save failed,
//! the colour field's selection, the domain being typed, the media cache's
//! measured size, the destructive row that is asking, the text row being
//! edited, the account call in flight and the password form. The settings
//! themselves are their stores' (`appearance`, `conversation_settings`,
//! `general_settings`, `trusted_domains`); what a row's change does is the
//! shell's (`shell/settings.rs`).

use std::collections::BTreeSet;

use rune::TextEdit;

use crate::appearance::Appearance;
use crate::conversation_settings::ConversationSettings;
use crate::design::BackgroundColour;
use crate::general_settings::GeneralSettings;
use papo_sdk::operations::profile::ProfileChange;

mod account_forms;
mod actions;
pub(crate) mod audit_filter;
mod audit_view;
pub(crate) mod audit_words;
mod camera_preview;
mod chip;
pub(crate) mod colour_field;
mod colour_tools;
mod controls;
mod emoji_form;
pub(crate) use controls::switch;
pub(crate) mod domain_field;
mod held;
mod ids;
mod lines;
mod list_search;
mod meter;
pub(crate) use meter::share as level_share;
mod nav;
mod ordered_row;
mod page_id;
pub(crate) mod password_form;
mod picture_row;
pub(crate) mod role_colour;
pub(crate) mod rows;
pub(crate) mod scope;
pub(crate) mod search;
mod sizes;
mod tile;
mod webhook_draft;
pub(crate) use sizes::{SizeChoice, SizeSetting, SizedMedia};
mod slider;
mod swatches;
pub(crate) mod text_row;
pub(crate) mod view;

pub(crate) use account_forms::{PasswordForm, PasswordProblem, Presence};
pub(crate) use held::{Held, HeldEvent};
pub(crate) use ids::{Change, RowId};
pub(crate) use page_id::PageId;
pub(crate) use scope::{Scope, ServerTarget};
pub(crate) use view::{holder, view};

/// The open panel's element key.
pub(crate) const SETTINGS_KEY: &str = "settings";
/// The search field's element key.
pub(crate) const SEARCH_KEY: &str = "settings-search";
/// The account pill's ⚙, which opens the panel and gets the keyboard back
/// when it closes.
pub(crate) const SETTINGS_BUTTON_KEY: &str = "account-settings";

/// The colour field's own state: which colour the arrows move, which page
/// of presets shows, and the harmony arrangement the next press applies.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ColourState {
    pub(crate) selected: usize,
    pub(crate) preset_page: usize,
    pub(crate) harmony: usize,
}

/// What a row saves: the settings its store holds after the change.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    Appearance(Appearance),
    Conversations(ConversationSettings),
    General(GeneralSettings),
    /// Voice and video's settings.
    Voice(crate::voice_settings::VoiceSettings),
    Trusted(BTreeSet<String>),
    /// Embedded players' switch and allowed sites.
    Players(crate::embedded_players::PlayerSettings),
    /// A profile field (`papo_sdk`'s `change_profile`).
    Profile(ProfileChange),
    Presence(Presence),
    /// Change password: the form still holds what it sends.
    Password,
    /// Clear media cache, run again.
    ClearCache,
    /// A profile photo or banner, as the editor saved it.
    ProfilePicture(ProfilePicture),
    /// The banner removed.
    RemoveBanner,
    /// A pick that couldn't be used: Try again opens the chooser again.
    PickPicture(crate::image_editor::state::Use),
    /// One of the account's notification switches, set to a value.
    Notification(papo_sdk::operations::settings::NotificationSwitch),
    /// Start at login, set on or off.
    StartAtLogin(bool),
    /// A server settings change, sent again as it was.
    Server(ServerTarget),
}

/// A profile photo or banner as the editor saved it: the staged picture
/// and the cut the SDK makes of it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ProfilePicture {
    pub(crate) account: papo_sdk::AccountId,
    pub(crate) use_: crate::image_editor::state::Use,
    pub(crate) staged: papo_sdk::StagedAttachment,
    pub(crate) edit: papo_sdk::AttachmentEdit,
}

impl Target {
    /// Whether it holds its store's whole value (Appearance, Conversations,
    /// General, the trusted domains) rather than one field or one call.
    fn is_snapshot(&self) -> bool {
        matches!(
            self,
            Target::Appearance(_)
                | Target::Conversations(_)
                | Target::General(_)
                | Target::Voice(_)
                | Target::Trusted(_)
                | Target::Players(_)
        )
    }
}

/// A save that failed: the row that shows its danger line, and the
/// settings it was saving, which Try again saves as they were.
#[derive(Clone, Debug, PartialEq)]
struct Failed {
    row: RowId,
    target: Target,
}

/// The open panel.
pub(crate) struct SettingsPanel {
    /// This panel among every one opened this run: a call's answer lands only on the panel it
    /// was sent from.
    serial: u64,
    /// Whose settings: the app's and the account's, or one server's.
    scope: Scope,
    /// The Audit log's filter chips, kept while the panel is open.
    pub(crate) audit_filter: audit_filter::AuditFilter,
    /// Add emoji's form: its picture and name, kept while the Emoji page shows.
    pub(crate) emoji_draft: scope::EmojiDraft,
    /// New webhook's form before it is sent.
    pub(crate) new_webhook: scope::NewWebhookForm,
    /// A webhook just made and its token, shown on its page until the page is left.
    pub(crate) made_webhook: Option<scope::MadeWebhook>,
    /// Server settings' New channel form before it is sent.
    pub(crate) new_channel: scope::NewChannelForm,
    /// Server settings' people search (a role's people, People and moderation).
    pub(crate) list_search: TextEdit,
    /// A role's colour while it changes on its disc.
    pub(crate) role_colour: scope::RoleColourEdit,
    page: PageId,
    pub(crate) search: TextEdit,
    /// The save that failed, if the last one under its row did.
    failed: Option<Failed>,
    /// A drag, drawn but not saved until it ends (§8: one write per
    /// change).
    held: Held,
    pub(crate) colour: ColourState,
    /// Trusted domains' field, and whether what it holds was refused.
    pub(crate) domain: TextEdit,
    pub(crate) domain_refused: bool,
    /// The last measured cache and attachment staging allocations.
    pub(crate) storage_usage: Option<crate::diagnostics::StorageUsage>,
    pub(crate) provider_storage: Option<crate::web_view::site_storage::Usage>,
    /// The cache is being cleared.
    pub(crate) clearing: bool,
    /// The destructive row asking its question, if one is.
    pub(crate) asking: Option<RowId>,
    /// The text row being edited, and its field.
    pub(crate) editing: Option<(RowId, TextEdit)>,
    /// The row whose account call is in flight: its control waits.
    pub(crate) waiting: Option<RowId>,
    pub(crate) password: PasswordForm,
    /// The password was changed while the panel is open.
    pub(crate) password_changed: bool,
}

impl SettingsPanel {
    pub(crate) fn new() -> SettingsPanel {
        static SERIALS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        SettingsPanel {
            serial: SERIALS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            scope: Scope::App,
            new_channel: scope::NewChannelForm::default(),
            emoji_draft: scope::EmojiDraft::default(),
            audit_filter: audit_filter::AuditFilter::default(),
            new_webhook: scope::NewWebhookForm::default(),
            made_webhook: None,
            list_search: TextEdit::new(""),
            role_colour: scope::RoleColourEdit::default(),
            page: PageId::Appearance,
            search: TextEdit::new(""),
            failed: None,
            held: Held::Idle,
            colour: ColourState::default(),
            domain: TextEdit::new(""),
            domain_refused: false,
            storage_usage: None,
            provider_storage: None,
            clearing: false,
            asking: None,
            editing: None,
            waiting: None,
            password: PasswordForm::default(),
            password_changed: false,
        }
    }

    /// The panel for server settings, as `account` sees its server, on Overview.
    pub(crate) fn for_server(account: papo_sdk::AccountId) -> SettingsPanel {
        SettingsPanel {
            scope: Scope::Server(account),
            page: PageId::ServerOverview,
            ..SettingsPanel::new()
        }
    }

    pub(crate) fn scope(&self) -> Scope {
        self.scope
    }

    /// This panel among every one opened this run.
    pub(crate) fn serial(&self) -> u64 {
        self.serial
    }

    pub(crate) fn page(&self) -> PageId {
        self.page
    }

    /// Shows `page`, the search cleared so the page shows.
    pub(crate) fn go(&mut self, page: PageId) {
        self.page = page;
        self.failed = None;
        self.asking = None;
        self.editing = None;
        self.password = PasswordForm::default();
        self.search = TextEdit::new("");
        self.list_search = TextEdit::new("");
        self.emoji_draft = scope::EmojiDraft::default();
        // The token shows once: leaving its page forgets it.
        let made_page = self
            .made_webhook
            .as_ref()
            .map(|made| PageId::ServerWebhook(made.webhook.id));
        if made_page != Some(page) {
            self.made_webhook = None;
        }
        self.role_colour = scope::RoleColourEdit::default();
    }

    /// The search as typed, trimmed; empty when there is none.
    pub(crate) fn query(&self) -> &str {
        self.search.text.trim()
    }

    /// The row whose save failed, which shows the danger line.
    pub(crate) fn failed_row(&self) -> Option<RowId> {
        self.failed.as_ref().map(|failed| failed.row)
    }

    /// The settings whose save failed, for Try again.
    pub(crate) fn failed_target(&self) -> Option<Target> {
        self.failed.as_ref().map(|failed| failed.target.clone())
    }

    /// The save of `target` under `row` worked, or did not.
    pub(crate) fn saved(&mut self, row: RowId, target: Target, ok: bool) {
        if ok {
            // A later save to the same store supersedes the failed one: Try
            // again would put back a snapshot older than what is saved now.
            let same_store = self.failed.as_ref().is_some_and(|failed| {
                failed.target.is_snapshot()
                    && std::mem::discriminant(&failed.target) == std::mem::discriminant(&target)
            });
            if self.failed_row() == Some(row) || same_store {
                self.failed = None;
            }
        } else {
            self.failed = Some(Failed { row, target });
        }
    }

    /// The settings a drag draws, while one draws any.
    pub(crate) fn draft(&self) -> Option<&Appearance> {
        self.held.draft()
    }

    /// Where the colour being dragged sat at the press.
    pub(crate) fn drag_origin(&self) -> Option<BackgroundColour> {
        self.held.origin()
    }

    /// The drag moves on `event`.
    pub(crate) fn held(&mut self, event: HeldEvent) {
        self.held = self.held.step(event);
    }
}

#[cfg(test)]
mod tests;
