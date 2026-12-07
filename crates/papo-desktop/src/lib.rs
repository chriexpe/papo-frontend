//! Papo's desktop client, on Rune.
//!
//! This crate owns the desktop presentation: windows, views, input, focus,
//! and platform integration. Accounts, sessions, messages, history, drafts
//! and media storage belong to the Papo SDK; nothing here keeps its own copy
//! of them. Rune types stay in this crate.
//!
//! The binary (`src/main.rs`) only calls [`run`].

mod account_switch;
mod account_watch;
mod allocator;
mod app_badge;
mod appearance;
mod attaching;
mod audio_store;
mod autostart;
mod avatar_photos;
mod badges;
mod call;
mod call_arrangement;
mod call_card;
mod call_devices;
mod call_engine;
mod call_fit;
mod call_growth;
mod call_keys;
mod call_layout;
mod call_layouts;
mod call_people;
mod call_pill;
mod call_places;
mod call_presentation;
mod call_scene;
mod call_spotlight;
mod call_stage;
mod call_stage_heights;
pub mod call_video;
mod call_videos;
mod call_viewer;
mod call_volumes;
mod camera_portal;
mod camera_source;
mod channel_pane;
mod checkbox;
mod compact_videos;
mod composer;
mod config_dir;
mod confirm;
mod conversation_settings;
mod design;
mod device_settings;
mod diagnostics;
mod direct_list;
mod direct_pane;
mod drop_card;
mod embedded_players;
mod emoji_images;
mod emoji_picker;
mod ffmpeg;
mod first_run;
mod fonts;
mod general_settings;
mod gif_picker;
mod gif_star;
mod glass;
mod global_shortcuts;
mod grain;
mod icons;
mod image_editor;
mod input_settings;
mod keep_playing;
mod keyring;
mod layout_prefs;
mod lifecycle;
mod link_cards;
mod links;
mod live_watch;
mod media_export;
mod media_store;
mod member_folds;
mod members_pane;
mod menu;
mod message_media;
mod navigation;
mod notice;
mod notifier;
mod own_profile;
mod packer;
mod participant_row;
mod person_avatar;
mod picker;
mod playback;
mod portal_request;
#[cfg(test)]
mod private_bus;
mod profile_dir;
mod progress_ring;
mod provider_players;
mod push_to_talk_key;
mod quick_strip;
mod quit_ask;
mod rail;
mod reaction_emoji;
mod recent_jumps;
mod reconnect_hints;
mod remove_server;
mod sample_frame;
mod sandbox;
mod save_folder;
mod saving;
mod screencast_portal;
mod sdk_bridge;
mod server_card;
mod server_list;
mod session_tasks;
mod settings;
mod shell;
mod shortcuts_anywhere;
mod shortcuts_sheet;
mod showroom;
mod sidebar;
mod sign_in;
mod strings;
mod system_font;
mod system_tray;
mod tabs;
mod timeline;
mod tray_call_notice;
mod tray_icon;
mod trusted_domains;
mod typing_line;
mod unsent_media;
mod video_store;
mod video_surface;
mod video_volume;
mod viewer;
mod voice_settings;
mod web_view;
mod window;
mod window_size;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use papo_sdk::{ClientConfig, DataRoot};

use crate::keyring::{Keyring, SecretService};
use crate::lifecycle::{Lifecycle, Start};
use crate::sdk_bridge::{Bridge, BridgeHost, OpenFailure, Post, Profile};
use crate::shell::Shell;

/// Starts the desktop client and blocks until its window closes and the SDK
/// has shut down. When Papo already runs, asks it to show its window and
/// returns at once.
///
/// # Errors
///
/// Returns Rune's error when the window cannot open, for example without a
/// Wayland or X11 display.
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Before any background thread starts so glibc arena/threshold limits apply
    // to every worker pool and native media library in the process.
    allocator::configure();
    init_logging();
    // Before anything else starts: a later launch only hands off and exits.
    let mut lifecycle = match Lifecycle::start() {
        Start::Running(lifecycle) => lifecycle,
        Start::HandedOff => return Ok(()),
    };
    strings::use_system_language();
    rune::set_app_id(window::APP_ID);
    // Rune ends the process the moment the app quits unless told otherwise;
    // the exit fence below runs after the window is gone.
    rune::orderly_exit();
    let keyring = Arc::new(Keyring::start(SecretService::default)?);
    // One handle for the players and the call engine, so what Papo plays goes into a call's echo
    // reference (`docs/design.md` §17.5).
    let local_playback = papo_call::LocalPlayback::new();
    let prefs = device_settings::SettingsFile::read();
    let media = call_engine::CallMedia::new(&prefs, &local_playback);
    let hidden = starts_hidden(&prefs);
    let opening = window_size::WindowSize::read(&prefs).opening(window::MIN_SIZE_PT);
    log::debug!("the window opens as {opening:?}");
    let app = rune::App::new(window::spec(opening.size_pt))
        // The window reopens as it closed (`window_size`).
        .maximized(opening.maximized)
        .on_window_geometry(Shell::window_geometry)
        // Closing hides the window to the tray while one shows Papo's icon;
        // otherwise the close request quits (`quit_ask`).
        .keep_running()
        .on_close(Shell::window_closing)
        // A quit doesn't close the window first on Linux (`shell::quitting`).
        .on_quit(Shell::app_quitting)
        // Closing while in a call or an upload runs asks first (`quit_ask`).
        .on_close_request(Shell::close_requested)
        // Read reports wait while the window is off screen.
        .on_visibility(Shell::window_visibility)
        // The channel shown while the window has the keyboard notifies not.
        .on_focus(Shell::window_focus)
        // A modifier key alone can be the push-to-talk key (`call_keys`); only the shell's own
        // `on_key` hears them, and it passes every other on.
        .modifier_keys()
        // Warm optional effect pipelines (isolated layers, backdrop blur) off
        // the UI thread once the first frame rests so opening Settings or media
        // controls never stalls on shader compilation.
        .prewarm_effects(rune::PrewarmEffects::ISOLATION | rune::PrewarmEffects::BACKDROP_BLUR)
        // Liquid glass on the floating surfaces: Rune's frame, with a lens
        // at each glass surface (`glass`).
        .compositor(glass::GlassCompositor::default());
    // Started hidden, the window opens from the tray's icon, or by itself
    // when no tray can show the icon (`Shell::started_hidden`).
    let app = if hidden { app.windowless() } else { app };
    let post = Arc::new(app.handle());
    let players = playback::engine(local_playback);
    let players_playback = Arc::clone(&players);
    app.handle()
        .update(move |shell, _tx| shell.share_playback(players_playback));
    let (devices, tests) = (Arc::clone(&media.devices), media.factory.device_tests());
    app.handle()
        .update(move |shell, _tx| shell.adopt_call_media(devices, tests));
    if hidden {
        // Before the tray and its watch can answer, so either one finding no
        // tray opens the window.
        app.handle().update(Shell::started_hidden);
    }
    let tray_grace = if hidden {
        TRAY_AT_LOGIN_GRACE
    } else {
        Duration::ZERO
    };
    lifecycle.attach(Arc::new(app.handle()), tray_grace);
    listen_to_notifications(app.handle());
    let tray_start = start_tray(&app.handle(), lifecycle.quitting_flag());
    let bridge = Rc::new(RefCell::new(BridgeSlot::NotStarted));
    let starter = Rc::clone(&bridge);
    let secrets = Arc::clone(&keyring);
    if hidden {
        // No first frame comes to start it: the accounts connect now, so
        // their notifications and the tray's counter work while hidden.
        *bridge.borrow_mut() = start_bridge(Arc::clone(&keyring), &post, &media.factory);
    }
    // Otherwise opening the profile (SQLite, restoring sessions) waits for
    // the first frame. `on_ready` runs again when Wayland recreates the
    // window; the bridge starts once.
    let app = app.on_ready(move |_window| {
        let mut slot = starter.borrow_mut();
        if matches!(*slot, BridgeSlot::NotStarted) {
            *slot = start_bridge(Arc::clone(&secrets), &post, &media.factory);
        }
        // A window made anew after closing to the tray: the timeline returns
        // to its place.
        post.update_if(|shell: &mut Shell, tx| shell.window_back(tx));
    });
    let result = app.try_run();
    // The exit fence: the window is gone; shut the SDK down before the
    // process ends, then the keyring it used. Papo's name goes last, once the
    // SDK has released the profile, so a launch waiting for it can open it.
    lifecycle.quitting();
    keyring.interrupt_reads();
    players.drain();
    if let BridgeSlot::Running(bridge) = bridge.replace(BridgeSlot::Unavailable) {
        bridge.shutdown();
    }
    keyring.close();
    if let Some(worker) = tray_start {
        worker.finish(Duration::from_secs(2));
    }
    lifecycle.stop();
    result?;
    Ok(())
}

/// Names the app to the notification server (its desktop entry gives the
/// icon), and opens what a click on one of its notifications points at:
/// the window comes forward with the server's activation token, as a later
/// launch's does (`lifecycle`), and the shell opens the message.
fn listen_to_notifications(app: rune::AppHandle<Shell>) {
    let identity = rune_notify::Identity::new(window::APP_ID, strings::window_title());
    if let Err(error) = rune_notify::register(&identity) {
        log::warn!("notifications carry no app name: {error}");
    }
    rune_notify::on_click(move |click| {
        lifecycle::AppControl::activate(&app, click.activation_token().map(str::to_owned));
        let id = click.id.clone();
        app.post(Box::new(move |shell: &mut Shell, _tx| {
            shell.notification_clicked(&id)
        }));
    });
}

/// How long a start at login waits for the panel's tray before it shows
/// the window instead: the panel may start after Papo.
const TRAY_AT_LOGIN_GRACE: Duration = Duration::from_secs(15);

/// Whether this launch starts hidden in the tray: a start at login
/// (`autostart`) with Start in the tray on.
fn starts_hidden(prefs: &rune::prefs::Prefs) -> bool {
    if !autostart::launched_at_login(std::env::args_os().skip(1)) {
        return false;
    }
    general_settings::GeneralStore::read(prefs)
        .settings()
        .start_in_tray
}

/// Makes the tray's icon off the main thread (it can wait seconds for the
/// session bus) and hands it to the shell.
fn start_tray(
    app: &rune::AppHandle<Shell>,
    quitting: Arc<std::sync::atomic::AtomicBool>,
) -> Option<lifecycle::ExitWorker> {
    let maker = app.clone();
    let spawned = lifecycle::ExitWorker::start("papo-tray-start", move || {
        let tray = system_tray::start(&maker);
        if !quitting.load(std::sync::atomic::Ordering::Acquire) {
            adopt_tray(&maker, tray);
        }
    });
    match spawned {
        Ok(worker) => Some(worker),
        Err(error) => {
            log::warn!("no tray icon: its thread did not start: {error}");
            adopt_tray(app, None);
            None
        }
    }
}

/// Hands the tray's icon, or its absence, to the shell.
fn adopt_tray(app: &rune::AppHandle<Shell>, tray: Option<rune::Tray>) {
    let handle = app.clone();
    app.update(move |shell, _tx| shell.adopt_tray(tray, &handle));
}

/// Whether the SDK bridge has started, once the first frame is ready.
enum BridgeSlot {
    NotStarted,
    Running(Bridge),
    /// It could not start, or the app is past its exit fence.
    Unavailable,
}

/// Starts the SDK bridge on the user's profile. When it cannot, the shell
/// hears so as if the client had failed to open; the window stays usable.
fn start_bridge(
    secrets: Arc<Keyring>,
    post: &Arc<rune::AppHandle<Shell>>,
    media: &Arc<papo_call::GstreamerMediaFactory>,
) -> BridgeSlot {
    if let Some(bridge) = try_start_bridge(secrets, post, media) {
        return BridgeSlot::Running(bridge);
    }
    post.post(Box::new(|shell: &mut Shell, _tx| {
        shell.sdk_failed(OpenFailure::Failed);
        true
    }));
    BridgeSlot::Unavailable
}

/// [`start_bridge`]'s work, logging why the bridge did not start.
fn try_start_bridge(
    secrets: Arc<Keyring>,
    post: &Arc<rune::AppHandle<Shell>>,
    media: &Arc<papo_call::GstreamerMediaFactory>,
) -> Option<Bridge> {
    let Some(root) = profile_dir::profile_dir() else {
        log::error!("no profile directory: neither XDG_DATA_HOME nor HOME is set");
        return None;
    };
    let profile = Profile {
        root: DataRoot::new(root),
        secrets,
        config: client_config(media),
    };
    let post: Arc<dyn Post<Shell>> = Arc::clone(post) as Arc<dyn Post<Shell>>;
    Bridge::start(profile, post)
        .inspect_err(|error| log::error!("the SDK bridge thread did not start: {error}"))
        .ok()
}

/// The SDK client's limits, its call engine (`CallMedia`), voice recorder and media exporter. A debug build run with
/// `PAPO_DEV_LOOPBACK=1` lets a server on plain-HTTP loopback (the SDK's test server) keep its
/// Secure sign-in cookie. While it is set the SDK connects only to loopback servers, so every
/// other saved server stays unreachable. Release builds never read the variable.
fn client_config(media: &Arc<papo_call::GstreamerMediaFactory>) -> ClientConfig {
    let config = ClientConfig {
        giphy: giphy_config(),
        media_engine: Some(Arc::clone(media) as Arc<dyn papo_sdk::MediaEngineFactory>),
        // The same factory records voice messages, so a recording and a call share one rule for
        // who has the microphone.
        voice_recorder: Some(Arc::clone(media) as Arc<dyn papo_sdk::VoiceRecorder>),
        // Video trims and sizes, and M4A trims: FFmpeg, found and checked on first use.
        media_exporter: Some(Arc::new(media_export::FfmpegExporter::default())),
        ..ClientConfig::default()
    };
    if cfg!(debug_assertions)
        && std::env::var_os("PAPO_DEV_LOOPBACK").is_some_and(|value| value == "1")
    {
        log::warn!(
            "PAPO_DEV_LOOPBACK: loopback servers only, Secure cookies allowed over plain HTTP"
        );
        return ClientConfig {
            insecure_loopback: true,
            ..config
        };
    }
    config
}

/// GIPHY's key, given when the app is built (release CI's secret, or the builder's own
/// environment); a build without one has none, and the GIF tab says so (`docs/design.md` §16.3).
/// Never printed.
const GIPHY_KEY: Option<&str> = option_env!("PAPO_GIPHY_API_KEY");

/// Whether this build can search GIPHY.
pub(crate) fn has_giphy_key() -> bool {
    giphy_config().is_some()
}

fn giphy_config() -> Option<papo_sdk::GiphyConfig> {
    let key = GIPHY_KEY.map(str::trim).filter(|key| !key.is_empty())?;
    papo_sdk::GiphyConfig::new(key.to_owned()).ok()
}

/// The log filter when `RUST_LOG` is not set: Papo's own crates at `info`,
/// everything else at `warn`.
const DEFAULT_LOG_FILTER: &str = "warn,papo_desktop=info";

fn init_logging() {
    // Only a logger set earlier in the process makes this fail; that one stays.
    let _ = env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or(DEFAULT_LOG_FILTER),
    )
    .try_init();
}
