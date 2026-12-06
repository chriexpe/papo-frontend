//! The shell's side of the settings panel (`docs/design.md` §8): opening
//! it from the account pill's ⚙ or Ctrl+, and closing it, Escape's order
//! (a choice's menu closes itself first, then the search clears, then the
//! panel closes), moving between pages, and each row's
//! change applied to the Appearance settings: drawn while a slider or a
//! colour is dragged, saved when it lets go, and otherwise saved at once.
//! A save that fails keeps the earlier value and shows the row's danger
//! line, with Try again.
//!
//! Owns these transitions; the choice menus are `settings_choices`', the
//! panel's look `settings`', the settings' storage `appearance`'s.

use rune::{Key, KeyEvent, TextEdit, Tx};

use super::Shell;
use crate::appearance::Appearance;
use crate::design::Background;
use crate::image_editor::state::Use;
use crate::settings::colour_field::ColourChange;
use crate::settings::{
    Change, HeldEvent, PageId, RowId, SEARCH_KEY, SETTINGS_BUTTON_KEY, SettingsPanel, Target,
};

impl Shell {
    /// The account pill's ⚙ or Ctrl+,: opens the panel on Appearance, or
    /// closes it.
    pub(crate) fn toggle_settings(&mut self, tx: &mut Tx) {
        // On first run the Appearance step owns the panel, and there is no app to set up yet.
        if self.settings_held() || self.first_run_step() != crate::first_run::Step::Off {
            return;
        }
        // Server settings give way to the app's.
        if self
            .settings
            .as_ref()
            .is_some_and(|panel| panel.scope() == crate::settings::Scope::App)
        {
            self.close_settings();
            tx.focus(SETTINGS_BUTTON_KEY, true);
            tx.instant();
            return;
        }
        self.close_settings();
        self.settings = Some(SettingsPanel::new());
        self.refresh_showroom();
        self.recording_follows_view();
        tx.focus(SEARCH_KEY, true);
        tx.instant();
    }

    /// Closes the panel; a drag still running is dropped, not saved, and Test microphone
    /// stops.
    pub(crate) fn close_settings(&mut self) {
        self.stop_server_admin();
        // A row's menu goes with its panel.
        if self
            .nav
            .menu
            .as_ref()
            .is_some_and(|menu| menu.trigger.starts_with("settings-"))
        {
            self.nav.menu = None;
        }
        if self.settings.take().is_some() {
            self.stop_microphone_test();
            self.stop_camera_test();
            self.voice_drag_cancelled();
            self.push_to_talk_key_row_left();
        }
    }

    /// Whether the panel holds against being dismissed (Escape, a press outside, ✕, either ⚙,
    /// Ctrl+,): while a new webhook is being created. Its token comes once, in the answer, and
    /// only to the panel that asked; closed, it would be lost for good. The call is short, and
    /// what ends the account (signing out, removing it) or its permission still closes it.
    pub(crate) fn settings_held(&self) -> bool {
        self.settings
            .as_ref()
            .is_some_and(|panel| panel.waiting == Some(RowId::NewWebhookCreate))
    }

    /// Escape with nothing left to clear, or a press outside: the panel
    /// closes and the account pill's ⚙ gets the keyboard back.
    pub(crate) fn dismiss_settings(&mut self, tx: &mut Tx) {
        if self.settings_held() {
            return;
        }
        let opener = match self.settings.as_ref().map(SettingsPanel::scope) {
            Some(crate::settings::Scope::Server(_)) => crate::channel_pane::SERVER_OPTIONS_KEY,
            _ => SETTINGS_BUTTON_KEY,
        };
        self.close_settings();
        tx.focus(opener, true);
        tx.instant();
    }

    #[cfg(test)]
    pub(crate) fn settings(&self) -> Option<&SettingsPanel> {
        self.settings.as_ref()
    }

    /// Escape inside the panel: the search clears first, then the panel
    /// closes. A choice's menu takes its own Escape before this.
    pub(crate) fn settings_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if key.key != Key::Escape {
            return false;
        }
        let Some(panel) = self.settings.as_mut() else {
            return false;
        };
        // An edit closes before the search does.
        if let Some((row, _)) = panel.editing.take() {
            tx.focus(row.key(), true);
            return true;
        }
        if panel.query().is_empty() {
            // The panel's own dismissal closes it.
            return false;
        }
        panel.search = TextEdit::new("");
        tx.focus(SEARCH_KEY, true);
        true
    }

    /// The search field's text, for its editor.
    pub(crate) fn settings_search_mut(&mut self) -> &mut TextEdit {
        let Shell {
            settings,
            search_spare,
            ..
        } = self;
        settings.as_mut().map_or_else(
            || {
                *search_spare = TextEdit::new("");
                search_spare
            },
            |panel| &mut panel.search,
        )
    }

    /// The search's ✕.
    pub(crate) fn settings_clear_search(&mut self, tx: &mut Tx) {
        if let Some(panel) = self.settings.as_mut() {
            panel.search = TextEdit::new("");
            tx.focus(SEARCH_KEY, true);
        }
    }

    /// A nav row, a sub-page's row or ←: shows `page`.
    pub(crate) fn settings_page(&mut self, page: PageId, _tx: &mut Tx) {
        let Some(panel) = self.settings.as_mut() else {
            return;
        };
        let left = panel.page();
        panel.go(page);
        if left == PageId::Voice && page != PageId::Voice {
            // The microphone and the camera close when their page goes, and the key row stops
            // listening.
            self.stop_microphone_test();
            self.stop_camera_test();
            self.push_to_talk_key_row_left();
        }
        self.page_opened(page);
    }

    /// What a page starts as it opens (its reads, its devices), however it was reached: the
    /// nav, a row, or the panel moving to the first page an account may use.
    pub(super) fn page_opened(&mut self, page: PageId) {
        match page {
            PageId::Voice => self.want_devices(),
            PageId::Diagnostics => self.measure_media_cache(),
            PageId::Profile => self.read_own_profile(),
            PageId::Players => self.players_page_opened(),
            // The page's emoji images are asked for as it opens.
            PageId::ServerEmoji => {
                self.want_emoji();
            }
            PageId::ServerWebhooks | PageId::ServerNewWebhook | PageId::ServerWebhook(_) => {
                self.webhooks_page_opened(page);
            }
            PageId::ServerAudit => self.audit_page_opened(),
            _ => {}
        }
    }

    /// A row's change: drawn while a drag runs, else saved.
    pub(crate) fn settings_change(&mut self, change: Change, tx: &mut Tx) {
        if let Change::Switch(row @ (RowId::ChannelAccess(..) | RowId::RolePermission(..)), on) =
            change
        {
            self.server_switch(row, on);
            return;
        }
        if let Change::Presence(presence) = change {
            self.save_presence(presence);
            return;
        }
        if let Change::Switch(RowId::PlayersOn, on) = change {
            self.settings_players_on(on, tx);
            return;
        }
        if let Change::Switch(RowId::StartAtLogin, on) = change {
            self.set_start_at_login(on);
            return;
        }
        if let Change::Switch(row, on) = change
            && let Some(switch) = Self::notification_switch(row, on)
        {
            self.save_notification_switch(row, switch);
            return;
        }
        if self.settings_voice_change(&change, tx) {
            return;
        }
        let Some(panel) = self.settings.as_mut() else {
            return;
        };
        let other = super::settings_conversations::applied(self.conversations.settings(), &change)
            .map(Target::Conversations)
            .or_else(|| {
                super::settings_general::applied(self.general.settings(), &change)
                    .map(Target::General)
            });
        if let Some(target) = other {
            panel.held(HeldEvent::Ended);
            let current = self.conversations.settings();
            let resizes = matches!(&target, Target::Conversations(next)
                if next.image_size != current.image_size || next.video_size != current.video_size);
            self.settings_save(change.row(), target, tx);
            if resizes {
                // Every box takes the new size: pictures are decoded for it.
                self.want_media();
            }
            // Autoplay videos and Keep playing when hidden apply at once.
            self.media_window_rules();
            return;
        }
        let current = panel
            .draft()
            .copied()
            .unwrap_or(*self.appearance.appearance());
        let colour = panel.colour;
        let (next, selected) = applied(&current, &change, colour.selected, colour.harmony);
        let Some(panel) = self.settings.as_mut() else {
            return;
        };
        panel.colour.selected = selected;
        if matches!(change, Change::Colours(ColourChange::Harmony)) {
            panel.colour.harmony += 1;
        }
        if dragging(&change) {
            panel.held(HeldEvent::Drew(next));
            return;
        }
        panel.held(HeldEvent::Ended);
        self.settings_save(change.row(), Target::Appearance(next), tx);
    }

    /// Saves `target` for `row`'s change; a failure shows under the row
    /// when the write comes back.
    pub(super) fn settings_save(&mut self, row: RowId, target: Target, tx: &mut Tx) {
        match target {
            Target::Appearance(appearance) => {
                self.saving_row = Some(row);
                self.set_appearance(appearance, tx);
            }
            Target::Conversations(settings) => self.set_conversations(settings, Some(row), tx),
            Target::General(settings) => self.set_general(settings, Some(row), tx),
            Target::Voice(settings) => self.set_voice(settings, Some(row), tx),
            Target::Players(settings) => self.set_players(settings, Some(row), tx),
            Target::Trusted(hosts) => {
                self.latest_rows.trusted = Some(row);
                if let Some(hosts) = self.content.trusted.replace(hosts) {
                    self.write_trusted(hosts, Some(row), tx);
                }
            }
            Target::Profile(change) => self.save_profile(row, change),
            Target::Presence(presence) => self.save_presence(presence),
            Target::Password => self.settings_password_save(tx),
            Target::ClearCache => self.clear_media_cache(tx),
            Target::ProfilePicture(picture) => self.save_profile_picture(picture),
            Target::RemoveBanner => self.remove_banner(),
            Target::PickPicture(Use::Emoji) => self.pick_emoji_picture(tx),
            Target::PickPicture(use_) => self.pick_profile_picture(use_, tx),
            Target::Notification(switch) => self.save_notification_switch(row, switch),
            Target::StartAtLogin(on) => self.set_start_at_login(on),
            Target::Server(target) => self.server_send(row, target),
        }
    }

    /// Try again under a row whose save failed: the same settings, saved
    /// again (not the change applied again, which would act on what is
    /// saved now: a colour added again, a harmony stepped again).
    pub(crate) fn settings_retry(&mut self, tx: &mut Tx) {
        let Some(panel) = self.settings.as_ref() else {
            return;
        };
        if let (Some(row), Some(target)) = (panel.failed_row(), panel.failed_target()) {
            self.settings_save(row, target, tx);
        }
    }

    /// A drag ended without letting go (Escape, the window losing focus,
    /// the pointer taken away): what it drew goes, and nothing is saved.
    pub(crate) fn settings_drag_cancelled(&mut self) {
        if let Some(panel) = self.settings.as_mut() {
            panel.held(HeldEvent::Ended);
        }
        self.voice_drag_cancelled();
    }

    /// The settings drawn: a drag's draft while one runs, else the saved
    /// ones.
    pub(crate) fn shown_appearance(&self) -> Appearance {
        self.settings
            .as_ref()
            .and_then(SettingsPanel::draft)
            .copied()
            .unwrap_or(*self.appearance.appearance())
    }
}

/// Whether `change` is a drag still running: drawn, not saved.
fn dragging(change: &Change) -> bool {
    matches!(
        change,
        Change::Slider { done: false, .. }
            | Change::Colours(ColourChange::Move { done: false, .. })
    )
}

/// `current` with `change` applied, and the colour the field's arrows act
/// on after it.
fn applied(
    current: &Appearance,
    change: &Change,
    selected: usize,
    harmony: usize,
) -> (Appearance, usize) {
    let mut next = *current;
    let mut selected = selected;
    match change {
        Change::Theme(theme) => next.theme = Some(*theme),
        Change::Density(density) => next.messages.density = *density,
        Change::Switch(RowId::Grouped, on) => next.messages.grouped = *on,
        Change::Switch(RowId::Stacked, on) => next.messages.stacked = *on,
        Change::Switch(RowId::SystemFont, on) => next.system_font = *on,
        Change::Accent(accent) => next.accent = *accent,
        Change::Direction(direction) => next.shape = direction.shape(),
        Change::Slider {
            row: RowId::Strength,
            value,
            ..
        } => {
            let colours = current.background.colours().to_vec();
            next.background = Background::new(&colours, *value);
        }
        Change::Slider {
            row: RowId::Glass,
            value,
            ..
        } => next.glass = value.clamp(0.0, 1.0),
        Change::Slider {
            row: RowId::Grain,
            value,
            ..
        } => next.grain = value.clamp(0.0, 1.0),
        Change::Slider {
            row: RowId::Slider(value_of),
            value,
            ..
        } => next.shape = current.shape.with(*value_of, *value),
        // The other rows' changes are their stores' (Conversations',
        // General's).
        Change::Switch(..)
        | Change::Slider { .. }
        | Change::Hue(..)
        | Change::Language(_)
        | Change::MediaSize(..)
        | Change::KeepPlaying(_)
        | Change::CompactVideos(_)
        | Change::NoiseSuppressionLevel(_)
        | Change::CallControls(_)
        | Change::LeavingCall(_)
        | Change::InputMode(_)
        | Change::Presence(_) => {}
        Change::Colours(colour) => {
            let (background, now) = super::settings_colours::colours_applied(
                &current.background,
                *colour,
                selected,
                harmony,
            );
            next.background = background;
            selected = now;
        }
    }
    (next, selected)
}
