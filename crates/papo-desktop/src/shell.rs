//! The root view: the app (the conversation surface with the composer pill),
//! and the server and account screens in the host that fits: the whole window
//! on first run or when no saved account can sign in, a popup over the app
//! otherwise.
//!
//! Owns presentation state (the composer's edit buffer and focus, which
//! screens are open, the "Connected to" pill) and the link to the SDK client.
//! Server, account and message state come from the SDK and are never copied
//! here: the account watch posts only what the shell decides with. Writing is
//! the composer's (`composer`, `shell/composer.rs`). The shown channel's
//! timeline is drawn above the composer (`shell/timeline.rs`).

use std::collections::HashMap;
use std::sync::Arc;

use papo_sdk::{AccountId, ServerId};
use rune::{Image, ImageCache};

use crate::account_watch::{self, Accounts};
use crate::composer::Composer;
use crate::navigation::Navigation;
use crate::reconnect_hints;
use crate::sdk_bridge::{BridgeHost, OpenFailure, RequestSlot, Sdk};
use crate::server_list;
use crate::sign_in::{Fields, Host, SignIn};
use crate::tabs::Tabs;
use crate::timeline::local_time::LocalTime;
use crate::{direct_list, live_watch};

/// The root view's state.
pub(crate) struct Shell {
    /// Each channel's edit buffer and where its draft stands.
    pub(crate) composer: Composer,
    /// Custom emoji images, decoded as content draws them.
    pub(crate) emoji_images: crate::emoji_images::EmojiImages,
    /// Whether the system asks for reduced motion, as the last view read it: Rune tells only
    /// the view (a change re-runs it), and Animate GIFs and emoji follows it unless set.
    pub(crate) system_reduced_motion: std::cell::Cell<bool>,
    /// Whether the settings panel last drawn was a server's: its holder keeps that panel's
    /// place after it closes, so the panel fades out where it was.
    settings_held_for_server: std::cell::Cell<bool>,
    /// Each channel's lane of draft writes, shared with the bridge's jobs.
    draft_writes: draft_writes::DraftWrites,
    /// A new message's local identity: random in the app, fixed in tests.
    local_ids: fn() -> papo_sdk::Uuid,
    /// "Enter to send".
    /// The Conversations settings.
    pub(crate) conversations: crate::conversation_settings::ConversationStore,
    /// The General settings: the language and Confirm external links.
    pub(crate) general: crate::general_settings::GeneralStore,
    /// The unsent message whose "Send again?" is open.
    resend: Option<outgoing::Resend>,
    /// The deletion waiting for its confirmation.
    deleting: Option<deleting::DeleteAsk>,
    sdk: Option<Sdk<Shell>>,
    stage: Stage,
    /// What the server and account screens hold. Kept outside the flow so a
    /// field's editor always has its text; reset, wiping the passwords, each
    /// time the screens close.
    fields: Fields,
    /// The flow's address probe and account requests; only the newest counts.
    sign_in_requests: RequestSlot,
    /// The renewing server's name and icon.
    server_card_requests: RequestSlot,
    /// Decodes server icons off the UI thread; set when the window starts.
    images: Option<Arc<ImageCache>>,
    /// The window's scale, device pixels per point, as last laid out:
    /// pictures decoded off the UI thread are decoded for it.
    scale: f32,
    /// Held by each change to the server list the flow makes, and by each
    /// probe, so a probe sees the removals sent before it.
    registry_writes: Arc<tokio::sync::Mutex<()>>,
    account_selections: accounts::Selections,
    /// Which server and channel are selected, the rail's order, the menu.
    nav: Navigation,
    /// Each server's decoded icon, and the bytes it was decoded from.
    icons: HashMap<ServerId, Image>,
    icon_bytes: HashMap<ServerId, Arc<[u8]>>,
    /// The newest reorder sent; only its answer counts.
    reorder_requests: RequestSlot,
    /// Diagnostics' media cache measurements.
    diagnostics_requests: RequestSlot,
    /// Diagnostics' Clear media cache, apart from the measurements so a
    /// measurement never drops its answer.
    clear_requests: RequestSlot,
    reorder: Reorder,
    /// The open timelines and the places of closed ones.
    tabs: Tabs,
    /// The Appearance settings.
    appearance: crate::appearance::AppearanceStore,
    /// The settings panel, while open.
    settings: Option<crate::settings::SettingsPanel>,
    /// The grain's tiles, made when the window starts.
    grain: Option<crate::grain::GrainTiles>,
    /// The system's interface font family, for "Use the system font"; none
    /// when the desktop names none.
    system_font: Option<&'static str>,
    /// How far the header and the foot floating over the conversation
    /// reach into it, top and bottom, as last laid out: what the shown
    /// timeline's rows count as hidden.
    floating_insets_pt: [f32; 2],
    /// The settings row whose change the Appearance writes carry, for its
    /// danger line if one fails; none for a change no row made (Ctrl+=).
    saving_row: Option<crate::settings::RowId>,
    /// The time zone and clock message times are read in.
    local_time: LocalTime,
    /// The sample server the first-run step and Settings' previews show (`crate::showroom`),
    /// built in the language in effect; none before the window starts.
    pub(crate) showroom: Option<crate::showroom::Showroom>,
    /// The showroom's server as the rail and the channel pane take one, built with it.
    pub(crate) showroom_entry: Option<server_list::ServerEntry>,
    /// The visible part of the surface that scrolls a Settings preview (its page's body), in
    /// window points: a sample scrolled out of it shows nothing.
    sample_clip: Option<(f32, f32)>,
    /// The height of the room under the Settings page's head, in points, as last measured: where
    /// a page's preview fits (`previews`). Kept across pages and openings, as the window is.
    settings_room_pt: Option<f32>,
    /// The top and bottom of the sample rows' viewport that shows now, in window points: a
    /// sample GIF or video plays by how much of it shows there, as the conversation's do in its
    /// own. None while no sample rows show.
    pub(crate) sample_span: Option<(f32, f32)>,
    /// The sample rows shown at the last poll (`poll_samples`).
    samples_shown: Vec<samples::SampleRows>,
    /// Whether this device finished the first run, and where that is saved.
    first_run: crate::first_run::FirstRun,
    /// Where the first run is.
    first_run_step: crate::first_run::Step,
    /// The Appearance step's panel, set aside while the server step shows, so "← Appearance"
    /// returns to its page as it was.
    first_run_panel: Option<crate::settings::SettingsPanel>,
    /// How much of the showroom the window has room for.
    first_run_room: crate::first_run::Room,
    /// The showroom's server icon (Papo's own), decoded when the window starts.
    pub(crate) showroom_icon: Option<Image>,
    /// When the shown timeline's place is next saved, on the window's
    /// clock; set while it moves.
    save_due_s: Option<f64>,
    /// When the wake asked for that save arrives; one at a time.
    save_wake_s: Option<f64>,
    /// The current local day, as days since 1970-01-01: date separators
    /// name it "Today".
    today: i64,
    /// When, on the window's clock, the day is checked again.
    day_ends_s: Option<f64>,
    /// Links waiting to open, trusted domains, the message under the pointer.
    content: content::Content,
    /// Whether the window is on screen (read reports wait while it is not)
    /// and has the keyboard (its shown channel is seen, §8).
    window: WindowState,
    /// The channel seen now (`sync_seen_channel`), which the notifier tells
    /// each account's session.
    seen: tokio::sync::watch::Sender<Option<crate::timeline::TimelineKey>>,
    /// The notifications shown this run, for a click to open.
    notified: Arc<crate::notifier::Shown>,
    /// A clicked notification waiting for its account to be shown.
    waiting_notified: Option<notified::Click>,
    notification_requests: RequestSlot,
    /// The last ⌛ press's number; each takes the next.
    seeks: u64,
    /// Each signed-in account's queue, quick reactions and people's
    /// activity.
    activity: HashMap<AccountId, activity::Activity>,
    /// The direct conversations, newest activity first.
    direct: direct_list::DirectRows,
    /// The conversation a card's Message opened, picked once the list
    /// holds it.
    awaited_dm: Option<papo_sdk_ui::DirectMessageId>,
    /// Whether a DM shows its profile pane and whether the sidebar is folded by choice,
    /// remembered across launches.
    layout: crate::layout_prefs::LayoutPrefs,
    /// The sidebar folded by the window's width, and open over the conversation.
    sidebar: crate::sidebar::Sidebar,
    /// The members pane: shown or not for this window, its sheet, its watch and folds.
    members: crate::members_pane::MembersPane,
    /// Server settings' watch of the account's resources, while they show.
    server_admin: Option<server_settings::AdminWatch>,
    /// The last ticket handed to that watch.
    admin_tickets: u64,
    /// The people this run has seen a conversation with, by account: an
    /// unblock reopens it (`set_blocked`).
    dm_peers: std::collections::BTreeSet<(AccountId, papo_sdk::Uuid)>,
    /// What the backend said about conversations that left the list.
    dm_access: std::collections::BTreeMap<papo_sdk_ui::DirectMessageId, direct::Asked>,
    /// The settings row that asked for each store's latest change: a write
    /// queued behind another reports to it.
    latest_rows: settings_file::LatestRows,
    /// The shown channel's description strip.
    description: description::Description,
    /// The notice pill, while one shows.
    notice: Option<crate::notice::Notice>,
    /// A control's tooltip: the one the pointer rests on, and whether it shows.
    tooltips: crate::tooltip::Tooltips,
    /// Whether a file drag is over the window: it dims and shows the drop
    /// card (`docs/design.md` §14.1).
    drop_hover: bool,
    /// Where the conversation was last drawn, in window points: the drop
    /// card centres in it.
    conversation_rect: [f32; 4],
    /// The watch on each tray tile still copying into staging.
    copy_watches: copies::CopyWatches,
    /// The voice recording under way, and the conversation it belongs to.
    recorder: recording::Recorder,
    /// The shown tray's keyboard and drag state.
    pub(crate) tray_ui: crate::composer::tray_ui::TrayUi,
    /// How your unsent messages' attachments are drawn, and what was read
    /// from staging for them.
    unsent: crate::unsent_media::UnsentMedia,
    unsent_reads: unsent::UnsentReads,
    /// A quit or close waiting for "Quit while uploading?".
    pub(crate) leaving: Option<crate::quit_ask::Leaving>,
    /// A quit or close waiting for "Leave the call and quit?".
    pub(crate) leaving_call: Option<crate::quit_ask::Leaving>,
    /// Whether this device was told that closing to the tray keeps a call going.
    call_tray_notice: crate::tray_call_notice::TrayCallNotice,
    /// The image editor, while open (`shell/editing.rs`).
    pub(crate) editor: Option<editing::OpenEditor>,
    /// Editor openings this run, so a read lands only on the one that
    /// asked.
    editor_openings: u64,
    /// People's photos and banners fetched this run.
    pub(crate) pictures: pictures::PictureCache,
    /// Pins and unpins on their way.
    pinning: reacting::Pinning,
    /// The server card's waiting and failed rows and its "Copied".
    card: server_card::CardState,
    /// The system tray's icon and whether a tray shows it.
    tray: system_tray::TrayState,
    /// Start at login (General › System).
    at_login: start_at_login::AtLogin,
    /// The window's size and state for the next launch.
    window_size: crate::window_size::WindowSize,
    /// Where Papo was, restored at launch and remembered after.
    last_place: last_place::LastPlaceState,
    /// The emoji and GIF picker, while open (`shell/emoji_picker.rs`, `shell/gif_picker.rs`).
    pub(crate) picker: Option<crate::picker::OpenPicker>,
    /// What a picker's search edits when no such tab is open: nothing reads it.
    picker_spare: rune::TextEdit,
    /// What the shell keeps for the GIF tab beyond the tab (`shell/gif_picker.rs`).
    gif: gif_picker::GifSide,
    /// The newest opening of a message from a panel; only its answer
    /// counts (`message_open`).
    openings: u64,
    /// The pins panel, while open.
    pins_panel: Option<pins::PinsPanel>,
    /// Whether the keyboard shortcuts sheet shows.
    shortcuts_open: bool,
    /// Ctrl+K's field and what it finds, while it is open.
    jump: Option<jump::Jump>,
    /// The last ask Ctrl+K's field sent; each takes the next.
    jump_asks: u64,
    /// The last places Ctrl+K jumped to, remembered across launches.
    recent_jumps: crate::recent_jumps::RecentJumps,
    /// The New message picker's state, while it is open.
    dm_picker: Option<new_message::DmPicker>,
    /// The search, open or folded with its query.
    search: Option<search::Search>,
    /// The last search's number; each search takes the next
    /// (`search_run`).
    search_runs: u64,
    /// What the search field edits while there is no search (Rune asks
    /// for a field during an event even as it goes).
    search_spare: rune::TextEdit,
    /// What had the keyboard when the pins panel opened, which gets it
    /// back when it closes.
    pins_return_focus: Option<String>,
    /// Received media as it loads (`docs/design.md` §14.4).
    media: crate::media_store::MediaStore,
    /// Where the shown timeline's GIFs are, for which animate.
    gif_places: received_media::GifPlaces,
    /// Sizes of attachments this device sent, read from the files: their received rows keep
    /// their unsent height.
    own_sizes: Arc<HashMap<crate::media_store::MediaKey, papo_sdk_ui::MediaSize>>,
    /// The exact SDK source of each embed picture the shown views want (its revision whole).
    relayed: HashMap<crate::media_store::MediaKey, papo_sdk::MediaSource>,
    /// Saves of received media, and the saved pill.
    saves: crate::saving::Saves,
    /// When the saved pill goes, on the window's clock.
    saved_pill_until_s: Option<f64>,
    /// Sensitive pictures the reader revealed this run (a spoiler stays revealed once pressed).
    revealed: Arc<std::collections::HashSet<crate::media_store::MediaKey>>,
    /// Files being fetched for Open, apart from the cards' saves.
    opening: std::collections::HashSet<crate::media_store::MediaKey>,
    /// Videos in messages: what is read, what plays (`docs/design.md` §14.5).
    videos: videos::Videos,
    /// Provider players (§15.3): the WebView thread, the store and their setting.
    players: players::Players,
    /// Audio in messages: what is read, what plays (`docs/design.md` §14.5).
    audio: audio::Audio,
    /// The one read of a video or an audio at a time.
    media_reads: media_reads::MediaReads,
    /// The viewer, while open.
    viewer: Option<crate::viewer::Viewer>,
    /// The viewer's video, while it shows one.
    viewer_video: Option<viewer_video::ViewerVideo>,
    /// Numbers the viewer's players, so a late one is let go.
    serial_viewer: u64,
    /// The viewer's room, as last laid out, in points.
    viewer_room: [f32; 2],
    /// The client's call and the rooms it can see (`call`).
    pub(crate) call: crate::call::CallState,
    /// What the shell keeps for calls beyond that (`shell/calls.rs`).
    calls: calls::CallSide,
    /// Voice and video, and the devices calls use (`shell/voice.rs`).
    voice: voice::VoiceSide,
    /// The push-to-talk key while Papo has the focus, and its row listening (`call_keys`).
    call_keys: crate::call_keys::CallKeys,
    /// Shortcuts anywhere: the desktop's `GlobalShortcuts` registration.
    anywhere: shortcuts_anywhere::AnywhereSide,
    /// The devices menu open, if one is (`shell/device_menu.rs`).
    voice_menu: Option<device_menu::DeviceMenu>,
    /// The instant the call state reads its rings at: the real clock in the app.
    instants: fn() -> std::time::Instant,
}

/// The reorder on its way to the SDK, and the newest one waiting for it.
#[derive(Default)]
struct Reorder {
    in_flight: bool,
    waiting: Option<Vec<ServerId>>,
}

/// Where the app stands.
pub(crate) enum Stage {
    /// The SDK has not opened, or has not said which accounts are saved.
    Starting,
    /// The SDK could not open; the app cannot work.
    Unavailable(OpenFailure),
    Running {
        /// The accounts' summary, as the account watch last posted it.
        accounts: Accounts,
        /// The server and account screens, when open.
        flow: Option<Box<SignIn>>,
        /// The server just signed in to, for the "Connected to" pill.
        connected: Option<String>,
        /// Signed-out accounts whose sign-in screen was shown, so closing it
        /// does not bring it straight back.
        offered: Vec<AccountId>,
    },
}

impl Default for Shell {
    #[expect(
        clippy::too_many_lines,
        reason = "one line per field of the shell's state"
    )]
    fn default() -> Self {
        Shell {
            composer: Composer::default(),
            emoji_images: crate::emoji_images::EmojiImages::default(),
            system_reduced_motion: std::cell::Cell::new(false),
            settings_held_for_server: std::cell::Cell::new(false),
            draft_writes: draft_writes::DraftWrites::default(),
            local_ids: papo_sdk::Uuid::new_v4,
            conversations: crate::conversation_settings::ConversationStore::default(),
            general: crate::general_settings::GeneralStore::default(),
            resend: None,
            deleting: None,
            sdk: None,
            stage: Stage::Starting,
            fields: Fields::default(),
            sign_in_requests: RequestSlot::default(),
            diagnostics_requests: RequestSlot::default(),
            clear_requests: RequestSlot::default(),
            server_card_requests: RequestSlot::default(),
            images: None,
            scale: 1.0,
            registry_writes: Arc::default(),
            account_selections: accounts::Selections::default(),
            nav: Navigation::default(),
            icons: HashMap::new(),
            icon_bytes: HashMap::new(),
            reorder_requests: RequestSlot::default(),
            reorder: Reorder::default(),
            tabs: Tabs::default(),
            appearance: crate::appearance::AppearanceStore::default(),
            settings: None,
            grain: None,
            system_font: None,
            floating_insets_pt: [0.0, 0.0],
            saving_row: None,
            local_time: LocalTime::system(),
            showroom: None,
            showroom_entry: None,
            sample_clip: None,
            settings_room_pt: None,
            sample_span: None,
            samples_shown: Vec::new(),
            first_run: crate::first_run::FirstRun::default(),
            first_run_step: crate::first_run::Step::Off,
            first_run_panel: None,
            first_run_room: crate::first_run::Room::Full,
            showroom_icon: None,
            save_due_s: None,
            save_wake_s: None,
            today: LocalTime::system().today(),
            day_ends_s: None,
            content: content::Content::default(),
            window: WindowState {
                presence: Presence::Shown,
                focused: false,
                quitting: false,
            },
            seen: tokio::sync::watch::channel(None).0,
            notified: Arc::default(),
            waiting_notified: None,
            notification_requests: RequestSlot::default(),
            seeks: 0,
            activity: HashMap::new(),
            card: server_card::CardState::default(),
            tray: system_tray::TrayState::default(),
            at_login: start_at_login::AtLogin::default(),
            window_size: crate::window_size::WindowSize::default(),
            last_place: last_place::LastPlaceState::default(),
            direct: direct_list::DirectRows::new(),
            awaited_dm: None,
            dm_peers: std::collections::BTreeSet::new(),
            layout: crate::layout_prefs::LayoutPrefs::default(),
            sidebar: crate::sidebar::Sidebar::default(),
            dm_access: std::collections::BTreeMap::new(),
            description: description::Description::default(),
            latest_rows: settings_file::LatestRows::default(),
            notice: None,
            tooltips: crate::tooltip::Tooltips::default(),
            drop_hover: false,
            conversation_rect: [0.0; 4],
            copy_watches: copies::CopyWatches::default(),
            recorder: recording::Recorder::default(),
            tray_ui: crate::composer::tray_ui::TrayUi::default(),
            unsent: crate::unsent_media::UnsentMedia::default(),
            unsent_reads: unsent::UnsentReads::default(),
            leaving: None,
            leaving_call: None,
            call_tray_notice: crate::tray_call_notice::TrayCallNotice::default(),
            editor: None,
            editor_openings: 0,
            pictures: pictures::PictureCache::default(),
            pinning: reacting::Pinning::default(),
            picker: None,
            picker_spare: rune::TextEdit::new(""),
            gif: gif_picker::GifSide::new(crate::has_giphy_key()),
            openings: 0,
            pins_panel: None,
            members: crate::members_pane::MembersPane::default(),
            server_admin: None,
            admin_tickets: 0,
            shortcuts_open: false,
            jump: None,
            jump_asks: 0,
            recent_jumps: crate::recent_jumps::RecentJumps::default(),
            dm_picker: None,
            search: None,
            search_runs: 0,
            search_spare: rune::TextEdit::new(""),
            pins_return_focus: None,
            media: crate::media_store::MediaStore::default(),
            gif_places: received_media::GifPlaces::default(),
            own_sizes: Arc::default(),
            relayed: HashMap::new(),
            saves: crate::saving::Saves::default(),
            saved_pill_until_s: None,
            opening: std::collections::HashSet::new(),
            revealed: Arc::default(),
            videos: videos::Videos::default(),
            players: players::Players::default(),
            audio: audio::Audio::default(),
            media_reads: media_reads::MediaReads::default(),
            viewer: None,
            viewer_video: None,
            serial_viewer: 0,
            viewer_room: [0.0, 0.0],
            // The desktop joins with the microphone on (§17.2) until Settings › Voice and video
            // can say otherwise.
            call: crate::call::CallState::new(true, calls::now()),
            calls: calls::CallSide::default(),
            voice: voice::VoiceSide::default(),
            call_keys: crate::call_keys::CallKeys::default(),
            anywhere: shortcuts_anywhere::AnywhereSide::default(),
            voice_menu: None,
            instants: calls::now,
        }
    }
}

/// The window's place on the desktop, as the shell hears of it.
#[derive(Clone, Copy)]
pub(crate) struct WindowState {
    presence: Presence,
    /// It has the keyboard.
    focused: bool,
    /// The app is quitting: the window closing now isn't a close to the tray.
    quitting: bool,
}

impl WindowState {
    /// On screen.
    fn shown(self) -> bool {
        self.presence == Presence::Shown
    }
}

/// Where the window is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Presence {
    Shown,
    /// Minimised, or covered whole: still a window.
    OffScreen,
    /// Closed while the app runs on (to the tray): the shown timeline keeps
    /// its place for when the window is back.
    Closed,
}

impl BridgeHost for Shell {
    fn sdk_opened(&mut self, sdk: Sdk<Self>) {
        sdk.watch(|client, updates| account_watch::run(client, updates, Shell::accounts_changed));
        sdk.watch(|client, updates| server_list::run(client, updates, Shell::servers_changed));
        sdk.watch(avatar_reads::watch);
        sdk.watch(|client, updates| live_watch::run(client, updates, Shell::activity_posted));
        sdk.watch(|client, updates| direct_list::run(client, updates, Shell::direct_posted));
        sdk.run(reconnect_hints::run);
        sdk.watch(crate::system_font::run);
        let shown = Arc::clone(&self.notified);
        sdk.watch(move |client, _updates| crate::notifier::run(client, shown));
        let seen = self.seen.subscribe();
        sdk.watch(move |client, _updates| crate::notifier::tell_seen(client, seen));
        self.start_calls(&sdk);
        self.sdk = Some(sdk);
        self.probe_shortcuts_anywhere();
        self.load_last_place();
    }

    fn sdk_failed(&mut self, failure: OpenFailure) {
        self.stage = Stage::Unavailable(failure);
    }
}

impl Shell {
    /// Where the person is.
    pub(crate) fn navigation(&self) -> &Navigation {
        &self.nav
    }

    /// The window starts (`AppSpec::setup`): the shell takes its image
    /// decoder and reads this device's trusted domains and reading
    /// settings.
    pub(crate) fn setup(&mut self, waker: rune::Waker) {
        self.videos.set_waker(Arc::clone(&waker));
        self.players.set_waker(Arc::clone(&waker));
        self.calls.videos.set_waker(Arc::clone(&waker));
        let images = ImageCache::new(waker);
        self.grain = Some(crate::grain::GrainTiles::new(&images));
        self.showroom_icon = Some(images.load(crate::showroom::SERVER_ICON));
        self.images = Some(Arc::new(images));
        let prefs = crate::device_settings::SettingsFile::read();
        self.content.trusted = crate::trusted_domains::Trusted::read(&prefs);
        self.layout = crate::layout_prefs::LayoutPrefs::read(&prefs);
        self.members.folds = crate::member_folds::MemberFolds::read(&prefs);
        self.window_size = crate::window_size::WindowSize::read(&prefs);
        self.recent_jumps = crate::recent_jumps::RecentJumps::read(&prefs);
        self.conversations = crate::conversation_settings::ConversationStore::read(&prefs);
        self.general = crate::general_settings::GeneralStore::read(&prefs);
        self.read_start_at_login();
        // Before the first frame: the window opens in the chosen language.
        crate::strings::use_language(self.general.settings().language);
        self.appearance = crate::appearance::AppearanceStore::read(&prefs);
        self.videos.volume = crate::video_volume::VideoVolume::read(&prefs);
        let (volumes, kept) = crate::call_volumes::CallVolumes::read(&prefs);
        self.calls.volumes = volumes;
        self.call.remember_volumes(kept);
        self.calls.stage_heights = crate::call_stage_heights::CallStageHeights::read(&prefs);
        self.calls.layouts = crate::call_layouts::CallLayouts::read(&prefs);
        self.read_voice(&prefs);
        self.call_tray_notice = crate::tray_call_notice::TrayCallNotice::read(&prefs);
        self.players.settings = crate::embedded_players::EmbeddedPlayers::read(&prefs);
        self.first_run = crate::first_run::FirstRun::read(&prefs);
    }

    /// Takes the account watch's summary, and opens the screens it calls for.
    pub(crate) fn accounts_changed(&mut self, accounts: Accounts) -> bool {
        match &mut self.stage {
            Stage::Unavailable(_) => return false,
            Stage::Starting => {
                self.stage = Stage::Running {
                    accounts,
                    flow: None,
                    connected: None,
                    offered: Vec::new(),
                };
                self.composer.focus();
            }
            Stage::Running {
                accounts: current,
                offered,
                ..
            } => {
                // An account that works again is offered again if it lapses.
                offered.retain(|id| accounts.signed_out.iter().any(|out| out.id == *id));
                *current = accounts;
            }
        }
        let saved = match &self.stage {
            Stage::Running { accounts, .. } => accounts.saved,
            _ => 0,
        };
        // A device that never saved an account starts at Appearance (§7).
        if self.first_run_accounts(saved) {
            return true;
        }
        let first_run = matches!(&self.stage, Stage::Running { accounts, flow: None, .. } if accounts.saved == 0);
        if first_run {
            let flow = SignIn::new(Host::Window, &mut self.fields);
            self.open_sign_in(flow, None);
        } else {
            self.offer_sign_in_again();
        }
        true
    }
}

pub(crate) use media_presses::MediaAction;
mod accounts;
pub(crate) use accounts::Selection;
mod activity;
mod app_keys;
pub(crate) mod appearance;
mod attaching;
mod audio;
mod audio_presses;
mod audio_reads;
mod audio_sources;
mod avatar_reads;
pub(crate) mod call_camera;
mod call_drawn;
mod call_floating;
mod call_go;
pub(crate) mod call_keys;
pub(crate) mod call_layout_menu;
mod call_notice;
mod call_people;
mod call_person;
mod call_pill;
mod call_places;
pub(crate) mod call_presentation;
mod call_quit;
pub(crate) mod call_screen;
mod call_spotlight;
mod call_stage_edge;
pub(crate) mod call_stage_view;
mod call_videos;
mod call_viewer;
mod calls;
mod camera_test;
mod composer;
mod composer_input;
mod content;
mod copies;
pub(crate) mod deleting;
mod description;
pub(crate) mod device_menu;
pub(crate) mod direct;
mod draft_writes;
mod editing;
mod emoji_decode;
mod emoji_images;
mod emoji_picker;
mod first_run;
mod first_run_view;
mod gif_favorites;
mod gif_picker;
mod gif_tiles;
pub(crate) mod header;
mod hover_bar;
mod jump;
mod jump_view;
mod last_place;
mod link_cards;
mod media_copy;
mod media_jobs;
mod media_menu;
mod media_presses;
mod media_reads;
mod members_pane;
mod message_keys;
mod message_menu;
mod message_open;
mod navigate;
mod new_message;
mod notified;
mod outgoing;
mod own_pictures;
mod picker;
mod pictures;
pub(crate) mod pins;
mod pins_panel;
mod player_events;
mod player_menu;
mod player_poll;
mod player_presses;
mod player_source;
mod player_viewer;
mod players;
mod prepared_tiles;
mod preview_wants;
mod previews;
mod profile_card;
mod profile_pane;
mod profile_pictures;
mod quitting;
mod reacting;
mod reactions_list;
mod reactors;
mod reading;
mod received_media;
mod recording;
mod recording_results;
mod replies;
mod samples;
mod search;
mod search_field;
mod search_hits;
mod search_hydration;
mod search_keys;
mod search_list;
mod search_open;
mod search_panel;
mod search_run;
mod server_card;
mod server_settings;
mod server_settings_audit;
mod server_settings_audit_view;
mod server_settings_choices;
mod server_settings_emoji;
mod server_settings_facts;
mod server_settings_roles;
mod server_settings_rows;
mod server_settings_send;
mod server_settings_webhook_reads;
mod server_settings_webhooks;
mod settings;
mod settings_account;
mod settings_choices;
mod settings_colours;
mod settings_conversations;
mod settings_diagnostics;
mod settings_file;
mod settings_general;
mod settings_notifications;
mod settings_password;
mod settings_players;
mod settings_voice;
mod shortcuts_anywhere;
mod sidebar;
mod sidebar_view;
mod sign_in_flow;
mod staged_files;
mod start_at_login;
mod system_tray;
#[cfg(test)]
mod tests;
mod timeline;
mod timeline_host;
mod title;
mod tooltips;
mod tray;
pub(crate) mod trim_editing;
mod trim_input;
mod unsent;
mod unsent_audio;
mod video_bytes;
pub(crate) mod video_editing;
mod video_menus;
mod videos;
mod view;
mod viewer;
mod viewer_input;
mod viewer_items;
mod viewer_video;
mod viewer_view;
mod voice;
mod window_size;

pub(crate) use new_message::{
    DIRECT_PILL_KEY, FIND_FIELD_KEY, NEW_MESSAGE_BUTTON_KEY, candidate_key,
};
pub(crate) use pictures::Pictures;
pub(crate) use settings_choices::SettingChoice;
pub(crate) use view::view;
