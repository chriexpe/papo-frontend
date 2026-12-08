//! The panel's own rules: which page a sub-page belongs to, the search's
//! folding, and what a row shows.

use super::rows::{Context, DiagnosticsFacts, Kind, page};
use super::search::{fold, results};
use super::{PageId, RowId};
use crate::appearance::Appearance;
use crate::conversation_settings::ConversationSettings;
use crate::design::Density;
use crate::general_settings::GeneralSettings;

static CONVERSATIONS: std::sync::LazyLock<ConversationSettings> =
    std::sync::LazyLock::new(ConversationSettings::default);
static GENERAL: std::sync::LazyLock<GeneralSettings> =
    std::sync::LazyLock::new(GeneralSettings::default);
static TRUSTED: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
static PLAYERS: std::sync::LazyLock<crate::embedded_players::PlayerSettings> =
    std::sync::LazyLock::new(crate::embedded_players::PlayerSettings::default);
static SITES: std::collections::BTreeSet<papo_sdk_ui::PlayerProvider> =
    std::collections::BTreeSet::new();
static DIAGNOSTICS: std::sync::LazyLock<DiagnosticsFacts> =
    std::sync::LazyLock::new(DiagnosticsFacts::default);
static VOICE: std::sync::LazyLock<crate::voice_settings::VoiceSettings> =
    std::sync::LazyLock::new(crate::voice_settings::VoiceSettings::default);

fn context(appearance: &Appearance) -> Context<'_> {
    Context {
        appearance,
        conversations: &CONVERSATIONS,
        general: &GENERAL,
        trusted: &TRUSTED,
        players: &PLAYERS,
        sites_with_data: &SITES,
        diagnostics: &DIAGNOSTICS,
        account: None,
        system_dark: true,
        system_font_known: false,
        reduced_motion: false,
        pictures: None,
        system: super::rows::SystemFacts {
            tray_shown: true,
            start_at_login: Some(false),
            at_login_note: None,
        },
        voice: super::rows::VoiceFacts {
            settings: &VOICE,
            tests_ready: true,
            devices_unavailable: false,
            processing_available: false,
            speech_detection_available: None,
            meter: super::rows::Meter::Off,
            camera: super::rows::CameraPreview::default(),
            listening: crate::call_keys::Listening::Off,
            anywhere: super::rows::AnywhereFacts::default(),
        },
        server: None,
    }
}

#[test]
fn sub_pages_go_back_to_appearance() {
    assert_eq!(PageId::Background.parent(), Some(PageId::Appearance));
    assert_eq!(PageId::Shape.nav(), PageId::Appearance);
    assert_eq!(PageId::Appearance.parent(), None);
}

#[test]
fn the_search_ignores_case_and_accents() {
    assert_eq!(fold("Aparência"), "aparencia");
    assert_eq!(fold("ESPAÇAMENTO"), "espacamento");
}

#[test]
fn the_search_finds_values_as_well_as_titles() {
    let appearance = Appearance::default();
    let cx = context(&appearance);
    // "Balanced" is Shape and type's value on the Appearance page, and the
    // starting point on its own page.
    let found = results("balanced", &cx);
    let pages: Vec<PageId> = found.iter().map(|(page, _)| *page).collect();
    assert_eq!(pages, vec![PageId::Appearance, PageId::Shape]);
}

#[test]
fn a_row_that_cannot_work_is_left_out() {
    let appearance = Appearance::default();
    let ids: Vec<RowId> = page(PageId::Appearance, &context(&appearance))
        .into_iter()
        .flat_map(|group| group.rows)
        .map(|row| row.id)
        .collect();
    assert!(!ids.contains(&RowId::SystemFont), "no system font named");
    assert!(
        !ids.contains(&RowId::Stacked),
        "Stack only at Extra compact"
    );
    let mut extra = Appearance::default();
    extra.messages.density = Density::ExtraCompact;
    let ids: Vec<RowId> = page(PageId::Appearance, &context(&extra))
        .into_iter()
        .flat_map(|group| group.rows)
        .map(|row| row.id)
        .collect();
    assert!(ids.contains(&RowId::Stacked));
}

#[test]
fn glass_is_a_slider_from_solid_to_liquid() {
    let appearance = Appearance::default();
    let glass = page(PageId::Appearance, &context(&appearance))
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|row| row.id == RowId::Glass)
        .map(|row| row.kind);
    let Some(Kind::Slider(slider)) = glass else {
        panic!("a slider");
    };
    assert_eq!((slider.min, slider.max), (0.0, 1.0));
    assert!(
        (slider.value - 0.5).abs() < f32::EPSILON,
        "frosted at first"
    );
}

#[test]
fn a_drag_draws_from_its_press_and_ends_without_a_draft() {
    use super::{Held, HeldEvent};
    use crate::design::BackgroundColour;
    let origin = BackgroundColour {
        hue_degrees: 30.0,
        vividness: 0.5,
    };
    let drawn = Appearance::default();
    let pressed = Held::Idle.step(HeldEvent::ColourPressed(origin));
    assert_eq!(pressed.origin(), Some(origin));
    assert_eq!(pressed.draft(), None, "nothing drawn before it moves");
    let moving = pressed.step(HeldEvent::Drew(drawn));
    assert_eq!(moving.origin(), Some(origin), "it moves from where it sat");
    assert_eq!(moving.draft(), Some(&drawn));
    let slider = Held::Idle.step(HeldEvent::Drew(drawn));
    assert_eq!(slider.origin(), None, "a slider has no colour to move");
    assert_eq!(moving.step(HeldEvent::Ended), Held::Idle);
}

/// Diagnostics' rows for `facts`, by row.
fn diagnostics_rows(facts: &DiagnosticsFacts) -> Vec<super::rows::Row> {
    let appearance = Appearance::default();
    let cx = Context {
        diagnostics: facts,
        ..context(&appearance)
    };
    page(PageId::Diagnostics, &cx)
        .into_iter()
        .flat_map(|group| group.rows)
        .collect()
}

fn sub_of(rows: &[super::rows::Row], id: RowId) -> Option<String> {
    rows.iter()
        .find(|row| row.id == id)
        .and_then(|row| row.sub.clone())
}

#[test]
fn connected_names_the_round_trip_once_a_heartbeat_was_answered() {
    use crate::diagnostics::Link;
    let mut facts = DiagnosticsFacts {
        server: Some("Lumen".to_owned()),
        link: Some(Link::Online {
            round_trip_ms: Some(42),
        }),
        ..DiagnosticsFacts::default()
    };
    let rows = diagnostics_rows(&facts);
    assert_eq!(
        sub_of(&rows, RowId::Connected).as_deref(),
        Some("42 ms to Lumen")
    );
    facts.link = Some(Link::Online {
        round_trip_ms: None,
    });
    let rows = diagnostics_rows(&facts);
    assert_eq!(
        sub_of(&rows, RowId::Connected).as_deref(),
        Some("Connected to Lumen")
    );
    facts.link = Some(Link::Offline);
    let rows = diagnostics_rows(&facts);
    let connected = rows.iter().find(|row| row.id == RowId::Connected).unwrap();
    assert_eq!(connected.title, "Not connected");
}

#[test]
fn without_an_account_there_is_no_connection_to_show() {
    let rows = diagnostics_rows(&DiagnosticsFacts::default());
    let ids: Vec<RowId> = rows.iter().map(|row| row.id).collect();
    assert!(!ids.contains(&RowId::Connected) && !ids.contains(&RowId::Reconnect));
    assert!(ids.contains(&RowId::ClearCache) && ids.contains(&RowId::Version));
    assert_eq!(sub_of(&rows, RowId::Cache), None, "not measured yet");
}

#[test]
fn the_media_cache_shows_its_measured_size() {
    let facts = DiagnosticsFacts {
        storage_usage: Some(crate::diagnostics::StorageUsage {
            total: 340 * 1024 * 1024,
            ordinary: 20 * 1024 * 1024,
            outgoing: 320 * 1024 * 1024,
            media: 13_002_342,
            staging: 300 * 1024 * 1024,
            staging_budget: 2 * 1024 * 1024 * 1024,
        }),
        ..DiagnosticsFacts::default()
    };
    let rows = diagnostics_rows(&facts);
    assert_eq!(sub_of(&rows, RowId::Cache).as_deref(), Some("12.4 MB used"));
    assert_eq!(
        sub_of(&rows, RowId::AttachmentStaging).as_deref(),
        Some("320 MB of 2 GB used · 300 MB in temporary files and editable originals")
    );
    assert_eq!(
        sub_of(&rows, RowId::ProfileStorage).as_deref(),
        Some("340 MB total · 20 MB charged to the cache budget")
    );
    assert_eq!(crate::strings::size(1000), "1 KB");
    assert_eq!(crate::strings::size(2_684_354_560), "2.5 GB");
    // The SDK's limits are binary: they read as round numbers.
    assert_eq!(
        crate::strings::size(papo_sdk::MAX_ATTACHMENT_BYTES),
        "100 MB"
    );
}

#[test]
fn embedded_player_usage_separates_http_cache_from_protected_website_data() {
    let facts = DiagnosticsFacts {
        provider_storage: Some(crate::web_view::site_storage::Usage {
            cache_bytes: 3 * 1024 * 1024,
            persistent_bytes: 12 * 1024,
        }),
        ..DiagnosticsFacts::default()
    };
    assert_eq!(
        sub_of(&diagnostics_rows(&facts), RowId::ProviderStorage).as_deref(),
        Some(
            "3 MB cache, 12 KB site data. Above 256 MB, idle sites release cached files. Cookies and site data stay until you clear them."
        )
    );
}

#[test]
fn clear_media_cache_asks_in_its_row_first() {
    let facts = DiagnosticsFacts {
        asking: Some(RowId::ClearCache),
        ..DiagnosticsFacts::default()
    };
    let rows = diagnostics_rows(&facts);
    let clear = rows.iter().find(|row| row.id == RowId::ClearCache).unwrap();
    let Kind::Destructive {
        question, asking, ..
    } = &clear.kind
    else {
        panic!("a destructive row");
    };
    assert!(*asking);
    assert_eq!(question, "Clear the cache?");
}

/// Voice and video's rows, by id, where processing runs or not.
fn voice_rows(processing_available: bool) -> Vec<RowId> {
    let appearance = Appearance::default();
    let base = context(&appearance);
    let cx = Context {
        voice: super::rows::VoiceFacts {
            processing_available,
            ..base.voice.clone()
        },
        ..base
    };
    page(PageId::Voice, &cx)
        .into_iter()
        .flat_map(|group| group.rows)
        .map(|row| row.id)
        .collect()
}

#[test]
fn voice_and_video_has_its_rows_and_the_processing_switches_only_where_they_run() {
    let without = voice_rows(false);
    assert_eq!(
        without,
        [
            RowId::CameraPreview,
            RowId::Microphone,
            RowId::InputVolume,
            RowId::MicLevel,
            RowId::InputMode,
            RowId::AutoSensitivity,
            RowId::Speaker,
            RowId::OutputVolume,
            RowId::TestSound,
            RowId::Camera,
            RowId::CallControls,
            RowId::LeavingCall,
            RowId::JoinMicOff,
        ]
    );
    let with = voice_rows(true);
    assert!(
        with.contains(&RowId::NoiseSuppression)
            && with.contains(&RowId::NoiseSuppressionLevel)
            && with.contains(&RowId::EchoCancellation)
    );
    assert_eq!(
        PageId::NAV[3],
        PageId::Voice,
        "between Notifications and General"
    );
}

#[test]
fn input_mode_shows_its_own_rows_and_a_sensitivity_set_by_hand_marks_the_level() {
    use crate::voice_settings::VoiceSettings;
    use papo_sdk::InputMode;
    let appearance = Appearance::default();
    let base = context(&appearance);
    let rows = |settings: &VoiceSettings| -> Vec<(RowId, Option<i8>)> {
        let cx = Context {
            voice: super::rows::VoiceFacts {
                settings,
                ..base.voice.clone()
            },
            ..context(&appearance)
        };
        page(PageId::Voice, &cx)
            .into_iter()
            .flat_map(|group| group.rows)
            .filter_map(|row| match row.kind {
                Kind::Meter(_, mark) => Some((row.id, mark)),
                _ if matches!(
                    row.id,
                    RowId::InputMode
                        | RowId::AutoSensitivity
                        | RowId::Sensitivity
                        | RowId::PushToTalkKey
                        | RowId::ReleaseDelay
                ) =>
                {
                    Some((row.id, None))
                }
                _ => None,
            })
            .collect()
    };
    let mut manual = VoiceSettings::default();
    manual.input.input.automatic_sensitivity = false;
    manual.input.input.sensitivity_dbov = -40;
    assert_eq!(
        rows(&manual),
        [
            (RowId::MicLevel, Some(-40)),
            (RowId::InputMode, None),
            (RowId::AutoSensitivity, None),
            (RowId::Sensitivity, None),
        ]
    );
    let mut push = manual.clone();
    push.input.input.mode = InputMode::PushToTalk;
    assert_eq!(
        rows(&push),
        [
            (RowId::MicLevel, None),
            (RowId::InputMode, None),
            (RowId::PushToTalkKey, None),
            (RowId::ReleaseDelay, None),
        ],
        "push to talk's own rows, and no mark: nothing is held back by level"
    );
}

#[test]
fn without_a_device_catalog_the_device_rows_say_the_system_s_are_used() {
    let appearance = Appearance::default();
    let base = context(&appearance);
    let cx = Context {
        voice: super::rows::VoiceFacts {
            devices_unavailable: true,
            tests_ready: false,
            ..base.voice.clone()
        },
        ..base
    };
    let rows: Vec<_> = page(PageId::Voice, &cx)
        .into_iter()
        .flat_map(|group| group.rows)
        .collect();
    let microphone = rows.iter().find(|row| row.id == RowId::Microphone).unwrap();
    assert!(
        matches!(microphone.kind, Kind::Value(_)),
        "no menu to wait on"
    );
    assert!(
        microphone
            .sub
            .as_deref()
            .is_some_and(|sub| sub.contains("Calls use the system's"))
    );
    assert!(
        !rows
            .iter()
            .any(|row| row.id == RowId::MicLevel || row.id == RowId::TestSound)
    );
}
