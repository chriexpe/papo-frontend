//! The settings panel's choice menus (`docs/design.md` §8, Rows: "a menu under the row"): each
//! choice row's menu with its current value ticked, and what a pick sets. A device row's menu is
//! `device_menu`'s; the rest come back here as a [`Change`] for `settings`.
//!
//! Owns the menus' items and the pick; what a change does is `settings`'.

use rune::Tx;

use super::Shell;
use crate::design::{Density, Theme};
use crate::general_settings::Language;
use crate::image_editor::state::Use;
use crate::menu::{MenuAction, MenuItem, OpenMenu, Placement};
use crate::settings::rows::{density_name, language_name, theme_name};
use crate::settings::{
    Change, PageId, Presence, RowId, SEARCH_KEY, SettingsPanel, SizeChoice, SizeSetting, SizedMedia,
};

/// What a choice's menu sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingChoice {
    Theme(Theme),
    Density(Density),
    Language(Language),
    Presence(Presence),
    /// Image size's, Video size's or Embed size's value.
    MediaSize(SizeSetting),
    /// Keep playing when hidden's value.
    KeepPlaying(crate::keep_playing::KeepPlaying),
    /// Compact videos' value.
    CompactVideos(crate::compact_videos::CompactVideos),
    /// A picture row's Change.
    ChangePicture(Use),
    /// The banner row's Remove.
    RemoveBanner,
    /// A devices menu's device of a kind (keyed as `device_menu` keys it), or the system default.
    Device(papo_sdk::AudioDeviceKind, Option<u64>),
    /// The cameras' menu's camera (keyed as `call_camera` keys it), or the system default.
    Camera(Option<u64>),
    /// Noise suppression level's value.
    NoiseSuppressionLevel(papo_sdk::NoiseSuppressionLevel),
    /// Call controls' value.
    CallControls(crate::voice_settings::CallControls),
    LeavingCall(crate::voice_settings::LeavingShows),
    /// Input mode's value.
    InputMode(papo_sdk::InputMode),
    /// The stage's devices menu: Voice and video settings.
    VoiceSettings,
    /// A server settings menu's pick.
    Server(super::server_settings_choices::ServerChoice),
    /// The server image row's Remove.
    RemoveServerImage,
}

impl Shell {
    /// A choice row: its menu under it, the current value ticked; `drawn`
    /// is the theme the window shows (the system's, until one is picked).
    pub(crate) fn settings_choice(&mut self, row: RowId, drawn: Theme, tx: &mut Tx) {
        if let Some(kind) = crate::settings::rows::device_kind(row) {
            self.open_device_menu(kind, row.key(), tx);
            return;
        }
        if row == RowId::Camera {
            self.open_camera_menu(row.key(), tx);
            return;
        }
        let own_menu = if row == RowId::ServerImage {
            Some(super::server_settings_choices::image_items(self))
        } else {
            self.server_choice_items(row)
                .or_else(|| super::settings_voice::voice_choice_items(self.voice_settings(), row))
        };
        if let Some(items) = own_menu {
            self.open_choice_menu(row, items, tx);
            return;
        }
        let appearance = self.shown_appearance();
        let items: Vec<MenuItem> = match row {
            RowId::Theme => Theme::ALL
                .into_iter()
                .map(|theme| {
                    let chosen = theme == drawn;
                    MenuItem::plain(
                        &format!("settings-theme-{theme:?}"),
                        theme_name(theme),
                        MenuAction::Setting(SettingChoice::Theme(theme)),
                        false,
                    )
                    .with_radio(chosen)
                })
                .collect(),
            RowId::Density => Density::ALL
                .into_iter()
                .map(|density| {
                    MenuItem::plain(
                        &format!("settings-density-{density:?}"),
                        density_name(density),
                        MenuAction::Setting(SettingChoice::Density(density)),
                        false,
                    )
                    .with_radio(appearance.messages.density == density)
                })
                .collect(),
            RowId::Presence => {
                let current = crate::settings::rows::account::chosen_presence(
                    self.account_facts().and_then(|facts| facts.presence),
                );
                [Presence::Available, Presence::Away, Presence::Busy]
                    .into_iter()
                    .map(|presence| {
                        MenuItem::plain(
                            &format!("settings-presence-{presence:?}"),
                            crate::settings::rows::account::presence_name(presence),
                            MenuAction::Setting(SettingChoice::Presence(presence)),
                            false,
                        )
                        .with_radio(presence == current)
                    })
                    .collect()
            }
            RowId::Language => {
                let current = self.general.settings().language;
                std::iter::once(Language::System)
                    .chain(crate::strings::languages().map(|(id, _)| Language::Locale(id)))
                    .map(|language| {
                        let key = match language {
                            Language::System => "settings-language-system".to_owned(),
                            Language::Locale(id) => format!("settings-language-{id}"),
                        };
                        MenuItem::plain(
                            &key,
                            language_name(language),
                            MenuAction::Setting(SettingChoice::Language(language)),
                            false,
                        )
                        .with_radio(language == current)
                    })
                    .collect()
            }
            RowId::Photo | RowId::Banner => self.picture_menu(row),
            RowId::ImageSize => size_items(SizeSetting::Images(
                self.conversations.settings().image_size,
            )),
            RowId::VideoSize => size_items(SizeSetting::Videos(
                self.conversations.settings().video_size,
            )),
            RowId::EmbedSize => size_items(SizeSetting::Embeds(
                self.conversations.settings().embed_size,
            )),
            RowId::KeepPlaying => keep_playing_items(self.conversations.settings().keep_playing),
            RowId::CompactVideos => {
                compact_videos_items(self.conversations.settings().compact_videos)
            }
            _ => return,
        };
        self.open_choice_menu(row, items, tx);
    }

    /// `row`'s menu of `items`, under it.
    fn open_choice_menu(&mut self, row: RowId, items: Vec<MenuItem>, tx: &mut Tx) {
        self.nav.menu = Some(OpenMenu::new(
            Placement::BelowEnd(row.key()),
            row.key(),
            items,
        ));
        tx.focus(crate::menu::MENU_KEY, true);
    }

    /// A choice's menu item was picked.
    pub(crate) fn settings_chosen(&mut self, choice: SettingChoice, tx: &mut Tx) {
        let change = match choice {
            SettingChoice::ChangePicture(use_) => return self.pick_profile_picture(use_, tx),
            SettingChoice::RemoveBanner => return self.remove_banner(),
            SettingChoice::Theme(theme) => Change::Theme(theme),
            SettingChoice::Density(density) => Change::Density(density),
            SettingChoice::Language(language) => Change::Language(language),
            SettingChoice::Presence(presence) => Change::Presence(presence),
            SettingChoice::MediaSize(size) => Change::MediaSize(size),
            SettingChoice::KeepPlaying(choice) => Change::KeepPlaying(choice),
            SettingChoice::CompactVideos(choice) => Change::CompactVideos(choice),
            SettingChoice::NoiseSuppressionLevel(level) => Change::NoiseSuppressionLevel(level),
            SettingChoice::CallControls(controls) => Change::CallControls(controls),
            SettingChoice::LeavingCall(leaving) => Change::LeavingCall(leaving),
            SettingChoice::InputMode(mode) => Change::InputMode(mode),
            SettingChoice::Device(kind, key) => return self.device_chosen(kind, key, tx),
            SettingChoice::Camera(key) => return self.camera_chosen(key, tx),
            SettingChoice::VoiceSettings => return self.open_voice_settings(tx),
            SettingChoice::Server(choice) => return self.server_chosen(choice, tx),
            SettingChoice::RemoveServerImage => {
                return self.server_send(
                    RowId::ServerImage,
                    crate::settings::ServerTarget::RemoveImage,
                );
            }
        };
        self.settings_change(change, tx);
    }

    /// The stage's devices menu's Voice and video settings: the panel opens on that page.
    pub(super) fn open_voice_settings(&mut self, tx: &mut Tx) {
        if self.settings.is_none() {
            self.settings = Some(SettingsPanel::new());
            self.refresh_showroom();
            self.recording_follows_view();
        }
        self.settings_page(PageId::Voice, tx);
        tx.focus(SEARCH_KEY, true);
        tx.instant();
    }
}

/// Keep playing when hidden's menu: each choice, `current` ticked.
fn keep_playing_items(current: crate::keep_playing::KeepPlaying) -> Vec<MenuItem> {
    crate::keep_playing::KeepPlaying::ALL
        .into_iter()
        .map(|choice| {
            MenuItem::plain(
                &format!("settings-keep-playing-{}", choice.saved()),
                crate::settings::rows::keep_playing_name(choice),
                MenuAction::Setting(SettingChoice::KeepPlaying(choice)),
                false,
            )
            .with_radio(choice == current)
        })
        .collect()
}

/// Compact videos' menu: each choice with what it does, `current` ticked.
fn compact_videos_items(current: crate::compact_videos::CompactVideos) -> Vec<MenuItem> {
    crate::compact_videos::CompactVideos::ALL
        .into_iter()
        .map(|choice| {
            MenuItem::plain(
                &format!("settings-compact-videos-{}", choice.saved()),
                crate::settings::rows::compact_videos_name(choice),
                MenuAction::Setting(SettingChoice::CompactVideos(choice)),
                false,
            )
            .with_sub(Some(
                crate::settings::rows::compact_videos_sub(choice).to_owned(),
            ))
            .with_radio(choice == current)
        })
        .collect()
}

/// A size row's menu (Image size's, Video size's or Embed size's): each preset with its box,
/// then Custom (starting at the current box).
fn size_items(current: SizeSetting) -> Vec<MenuItem> {
    let (width, height) = current.max_size_pt();
    let media = match current.media() {
        SizedMedia::Images => "image",
        SizedMedia::Videos => "video",
        SizedMedia::Embeds => "embed",
    };
    [
        SizeChoice::Small,
        SizeChoice::Medium,
        SizeChoice::Large,
        SizeChoice::Custom,
    ]
    .into_iter()
    .map(|choice| {
        let chosen = choice == current.choice();
        // Custom keeps its own sizes when it is already chosen.
        let picked = if chosen {
            current
        } else {
            current.with(choice, width, height)
        };
        let dims = (choice != SizeChoice::Custom).then(|| {
            let (w, h) = picked.max_size_pt();
            crate::strings::settings_size_dims(w, h)
        });
        // Keyed by the choice, not its translated name.
        MenuItem::plain(
            &format!("settings-{media}-size-{choice:?}"),
            crate::settings::rows::size_name(choice),
            MenuAction::Setting(SettingChoice::MediaSize(picked)),
            false,
        )
        .with_sub(dims)
        .with_radio(chosen)
    })
    .collect()
}
