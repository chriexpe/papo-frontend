//! The shell's side of calls (`docs/design.md` §17): starting the watches and the control task
//! when the SDK opens, taking in what they post, turning the stage's presses into
//! [`call::Event`]s and carrying out their effects (controls to the SDK, media quieted when a
//! call starts), waking when a talking ring's hold runs out, and the stage's place in the
//! header; and telling the call state when the window moves to another conversation. The
//! call's state and its rules are `call`'s; the stage's look is `call_stage`'s; the call pill
//! and its card are `shell/call_pill.rs`'s.

use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};

use papo_sdk::{AccountId, CallAttemptId, CallError, Uuid};
use papo_sdk_ui::{CallView, ClientCall};
use rune::Tx;
use tokio::sync::mpsc;

use super::Shell;
use crate::avatar_photos::AvatarOwner;
use crate::call::control::Command;
use crate::call::pill::Pill;
use crate::call::{self, Effect, Event};
use crate::menu::Placement;
use crate::sdk_bridge::Sdk;
use crate::timeline::TimelineKey;

/// What the shell keeps for calls beyond the call state.
#[derive(Default)]
pub(crate) struct CallSide {
    /// Where the presses for the call go, once the SDK is open.
    pub(super) commands: Option<mpsc::UnboundedSender<Command>>,
    /// When, on the window's clock, the shell wakes for a ring's hold or a talker's recency.
    pub(super) wake_s: Option<f64>,
    /// The stage's parts as last laid out, for how many avatars fit.
    pub(super) stage_widths: crate::call_stage::StageWidths,
    /// The call pill's name slot texts as last laid out: a shed name keeps its width.
    pub(super) slots: HashMap<String, f32>,
    /// The open call card: the attempt it shows and the pill it grew from.
    pub(super) card: Option<super::call_pill::OpenCard>,
    /// The pointer is on the call pill.
    pub(super) pill_hovered: bool,
    /// Where each person's volume is kept on this device.
    pub(super) volumes: crate::call_volumes::CallVolumes,
    /// The conversation shown, and the call channel whose stage that was, if one: moving on
    /// from it puts a seen ending away.
    pub(super) place: (Option<TimelineKey>, Option<(AccountId, Uuid)>),
    /// The card's Go to, waiting for its account to show on its server (`call_go`).
    pub(super) go_waiting: Option<(AccountId, Uuid)>,
    /// The call's presenters (`call_videos`).
    pub(super) videos: crate::call_videos::CallVideos,
    /// When, on the window's clock, the shell wakes for a picture that gets stuck.
    pub(super) stuck_wake_s: Option<f64>,
    /// When a speaker waiting their turn is featured (`call_spotlight`), to wake for it.
    pub(super) speaker_due: Option<Instant>,
    /// Who is where on the stage and in the viewer (`call_places`).
    pub(super) places: crate::call_places::CallPlaces,
    pub(super) growth: std::cell::RefCell<Option<(super::call_stage_view::Growth, f32)>>,
    /// Presenter changes waiting for the placement at the end of the current poll.
    pub(super) interest_pending: bool,
    /// Which picture the stage spotlights (`call_spotlight`).
    pub(super) spotlight: crate::call_spotlight::Spotlight,
    /// How the call shows besides its stage (`call_presentation`).
    pub(super) presentation: crate::call_presentation::Presentation,
    /// The call viewer's room, as last laid out: its picture's or Grid's width and height.
    pub(super) viewer_room: [f32; 2],
    /// Each call channel's video stage height (`call_stage_heights`).
    pub(super) stage_heights: crate::call_stage_heights::CallStageHeights,
    /// The layouts chosen on this device (`call_layouts`).
    pub(super) layouts: crate::call_layouts::CallLayouts,
    /// The video stage's height as last drawn, where a drag of its edge starts.
    pub(super) stage_drawn_pt: f32,
    /// While its edge is dragged: the channel's height before, put back on a cancel.
    pub(super) stage_drag_was: Option<super::call_stage_edge::HeightWas>,
    /// What presses asked the camera's access for, until the portal answers (`call_camera`).
    pub(super) camera_wishes: Vec<super::call_camera::CameraWish>,
    /// The screen shares asked for, and the picker open (`call_screen`).
    pub(super) screen: super::call_screen::ScreenShares,
    /// Remote participants currently sharing a screen in this attempt, so newly started shares
    /// are announced once in the polite live region (`docs/design.md` §17.10).
    pub(super) announced_sharers: BTreeSet<Uuid>,
}

impl Shell {
    /// Starts the call's watches and its control task on the open client.
    pub(super) fn start_calls(&mut self, sdk: &Sdk<Shell>) {
        sdk.watch(|client, updates| {
            call::watch::client_call(client, updates, Shell::client_call_posted)
        });
        sdk.watch(|client, updates| {
            call::watch::accounts(client, updates, Shell::call_account_posted)
        });
        let (commands, inbox) = mpsc::unbounded_channel();
        self.calls.commands = Some(commands);
        sdk.watch(move |client, updates| {
            call::control::run(client, updates, inbox, Shell::call_join_answered)
        });
    }

    /// Plays media through `local`, the handle the call engine offers its calls on, so a call's
    /// echo canceller hears what Papo plays. Called once, before any player opens.
    pub(crate) fn share_playback(&mut self, local: papo_call::LocalPlayback) {
        self.videos.use_engine(crate::playback::engine(local));
    }

    /// The client's call now. Redraws only when what is drawn of it changes: a new round trip
    /// with the card folded changes nothing on screen.
    pub(crate) fn client_call_posted(&mut self, view: Option<ClientCall>, tx: &mut Tx) -> bool {
        call::trace::changed(self.call.client(), view.as_ref());
        let before_attempt = self
            .call
            .active()
            .map(|active| (active.account, active.attempt));
        let before = self.call_drawn();
        let notice_before = self.notice.clone();
        if let Some(ClientCall::Active(active)) = &view {
            // A call that started elsewhere (a Rejoin, another device's switch) follows the
            // devices as they come and go too.
            self.want_devices();
            self.want_avatars(
                active.account,
                active
                    .participants
                    .iter()
                    .map(|participant| AvatarOwner::User(participant.user)),
            );
        }
        self.call_step(Event::ClientPosted(view), tx);
        let after_attempt = self
            .call
            .active()
            .map(|active| (active.account, active.attempt));
        if before_attempt != after_attempt {
            self.call_keys.call_changed();
            self.anywhere.state.call_changed();
            self.calls.announced_sharers.clear();
        }
        self.announce_remote_screen_shares(before_attempt == after_attempt, tx);
        // The spotlight first: the presentation asks it what is featured.
        self.spotlight_follows_call(tx);
        self.presentation_follows_call(tx);
        self.follow_call_videos();
        self.screen_call_moved();
        self.tray_follows_call();
        let question_gone = self.call_ended_while_asking(tx);
        self.card_follows_pill();
        self.close_gone_person_menu();
        self.close_empty_people_list();
        // A notice the call raised is drawn too, and a question the call's end took away.
        question_gone || before != self.call_drawn() || notice_before != self.notice
    }

    /// Announces remote participants who newly started sharing their screen in this attempt.
    fn announce_remote_screen_shares(&mut self, same_attempt: bool, tx: &mut Tx) {
        let Some(active) = self.call.active() else {
            self.calls.announced_sharers.clear();
            return;
        };
        let self_user = active.account.user();
        let mut current = BTreeSet::new();
        let mut started: Vec<String> = Vec::new();
        for participant in &active.participants {
            if participant.user != self_user && participant.device.is_some_and(|d| d.screen_sharing)
            {
                current.insert(participant.user);
                if same_attempt && !self.calls.announced_sharers.contains(&participant.user) {
                    let name = participant
                        .nickname
                        .as_deref()
                        .or(participant.username.as_deref())
                        .unwrap_or_else(|| crate::strings::someone())
                        .to_owned();
                    started.push(name);
                }
            }
        }
        self.calls.announced_sharers = current;
        for name in started {
            tx.announce(
                crate::strings::call_person_screen(&name),
                rune::LiveRegion::Polite,
            );
        }
    }

    /// `account`'s rooms and voice access now; `None` once its session closed.
    pub(crate) fn call_account_posted(
        &mut self,
        account: AccountId,
        view: Option<CallView>,
        tx: &mut Tx,
    ) -> bool {
        // Only the shown server's account's rooms are drawn; another's change redraws nothing,
        // unless it is the account of the client's call, whose pill reads its voice access
        // (a Rejoin coming or going).
        let changed =
            self.shown_account() == Some(account) && self.call.account(account) != view.as_ref();
        let pill_before = self.call_of(account).then(|| self.call_pill());
        if let Some(view) = &view {
            let people = |view: &CallView| -> BTreeSet<Uuid> {
                view.rooms
                    .values()
                    .flat_map(|room| room.participants.iter().map(|participant| participant.user))
                    .collect()
            };
            let now = people(view);
            if self.call.account(account).map(people).as_ref() != Some(&now) {
                self.want_avatars(account, now.into_iter().map(AvatarOwner::User));
            }
        }
        self.call_step(Event::AccountPosted(account, view), tx);
        self.close_empty_people_list();
        changed || pill_before.is_some_and(|before| before != self.call_pill())
    }

    /// Whether the client's call, or its ending still shown, is `account`'s.
    fn call_of(&self, account: AccountId) -> bool {
        let active = self.call.active().map(|active| active.account);
        let ended = self.call.shown_ending().map(|ending| ending.account);
        active.or(ended) == Some(account)
    }

    /// The SDK answered Join number `join`.
    fn call_join_answered(&mut self, join: u64, result: Result<CallAttemptId, CallError>) -> bool {
        let effects = self
            .call
            .step(Event::JoinAnswered { join, result }, (self.instants)());
        // Only the call's own view raises a notice.
        let _ = self.run_call_effects(effects);
        true
    }

    /// Join, on the shown call channel's stage.
    pub(crate) fn call_join_pressed(&mut self) {
        self.join_camera_settled();
        let Some(key) = self.shown_call_channel() else {
            return;
        };
        // The devices are listed while the call starts, so a chosen one is found in time.
        self.want_devices();
        self.call_press(Event::JoinPressed {
            account: key.account,
            channel: key.channel,
        });
    }

    /// The stage's microphone before Join.
    pub(crate) fn call_join_mic_pressed(&mut self) {
        self.call_press(Event::JoinMicPressed);
    }

    /// The call's microphone control.
    pub(crate) fn call_mic_pressed(&mut self) {
        self.call_press(Event::MicPressed);
    }

    /// The call's sound control.
    pub(crate) fn call_sound_pressed(&mut self) {
        self.call_press(Event::SoundPressed);
    }

    /// Leave, on a stage or in the call viewer: the shown call channel's call, else the
    /// client's (the viewer opened from picture in picture or from the call shown here).
    pub(crate) fn call_leave_pressed(&mut self) {
        let shown = self
            .shown_call_channel()
            .map(|key| (key.account, key.channel));
        let client = self
            .call
            .active()
            .map(|active| (active.account, active.channel));
        // The call you're in first: a stage you're outside has no Leave.
        let Some((account, channel)) = client.or(shown) else {
            return;
        };
        self.call_press(Event::LeavePressed { account, channel });
    }

    /// A person's row under call channel `channel`: their card opens beside it.
    pub(crate) fn call_person_pressed(
        &mut self,
        account: AccountId,
        channel: &str,
        user: Uuid,
        row_key: String,
        tx: &mut Tx,
    ) {
        let Ok(channel) = Uuid::parse_str(channel) else {
            return;
        };
        self.worked_outside();
        let key = TimelineKey { account, channel };
        self.open_card(key, user, Placement::Beside(row_key.clone()), row_key, tx);
    }

    /// The stage's `part` was laid out `width_pt` wide.
    pub(crate) fn stage_measured(&mut self, part: crate::call_stage::StagePart, width_pt: f32) {
        use crate::call_stage::StagePart;
        let widths = &mut self.calls.stage_widths;
        let slot = match part {
            StagePart::Stage => &mut widths.stage,
            StagePart::Line => &mut widths.line,
            StagePart::Controls => &mut widths.controls,
        };
        if *slot != Some(width_pt) {
            *slot = Some(width_pt);
        }
    }

    /// How many are in call channel `channel`'s call, as the shown server's account sees it.
    pub(super) fn in_call_count(&self, channel: &str) -> usize {
        match (self.shown_account(), Uuid::parse_str(channel)) {
            (Some(account), Ok(channel)) => self.call.count(account, channel),
            _ => 0,
        }
    }

    /// The account whose channels the list shows.
    pub(super) fn shown_account(&self) -> Option<AccountId> {
        self.nav
            .selected()
            .and_then(|server| server.account.as_ref())
            .map(|account| account.id)
    }

    /// The window's clock: a ring's hold or a shown talker's 8 s ran out (the only wakes asked
    /// for). Returns whether what is drawn changed.
    pub(super) fn poll_call(&mut self, clock_s: f64, tx: &mut Tx) -> bool {
        if !self.calls.wake_s.is_some_and(|wake_s| wake_s <= clock_s) {
            return false;
        }
        self.calls.wake_s = None;
        let before = self.call_drawn();
        self.call_step(Event::Tick, tx);
        self.calls.interest_pending = true;
        before != self.call_drawn()
    }

    /// The shown server channel's name.
    pub(super) fn shown_channel_name(&self) -> Option<&str> {
        let server = self.nav.selected()?;
        let id = self.nav.selected_channel()?;
        let entry = server.channels.iter().find(|entry| entry.id == id)?;
        Some(entry.name.as_str())
    }

    /// The shown conversation, if it is a call channel.
    pub(super) fn shown_call_channel(&self) -> Option<TimelineKey> {
        if self.nav.direct_shown() {
            return None;
        }
        let server = self.nav.selected()?;
        let account = server.account.as_ref()?.id;
        let id = self.nav.selected_channel()?;
        let entry = server.channels.iter().find(|entry| entry.id == id)?;
        if !entry.call {
            return None;
        }
        let channel = Uuid::parse_str(id).ok()?;
        Some(TimelineKey { account, channel })
    }

    pub(crate) fn call_press(&mut self, event: Event) {
        let effects = self.call.step(event, (self.instants)());
        // Only the call's own view raises a notice, and it never comes through a press.
        let _ = self.run_call_effects(effects);
    }

    pub(super) fn call_step(&mut self, event: Event, tx: &mut Tx) {
        let effects = self.call.step(event, (self.instants)());
        if let Some(notice) = self.run_call_effects(effects) {
            self.call_notice(notice, tx);
        }
        self.schedule_call_wake(tx);
    }

    /// Runs `effects`; the notice they call for that says most, which needs the window's
    /// clock.
    fn run_call_effects(
        &mut self,
        effects: rune::machine::Effects<Effect>,
    ) -> Option<call::CallNotice> {
        let mut notice = None;
        for effect in effects {
            let command = match effect {
                Effect::Join {
                    join,
                    account,
                    channel,
                    settings,
                } => Command::Join {
                    join,
                    account,
                    channel,
                    settings,
                },
                Effect::CancelJoin { join } => Command::CancelJoin { join },
                Effect::Control {
                    account,
                    attempt,
                    control,
                } => Command::Control {
                    account,
                    attempt,
                    control,
                },
                Effect::QuietMedia => {
                    // Joining pauses any media sound (§17.5); media played later sounds alongside.
                    self.quiet_other_media();
                    self.quiet_players();
                    continue;
                }
                Effect::Notice(said) => {
                    // One pill: the notice that says most is the one said.
                    if notice.is_none_or(|kept: call::CallNotice| said.rank() < kept.rank()) {
                        notice = Some(said);
                    }
                    continue;
                }
            };
            match &self.calls.commands {
                Some(commands) => {
                    if commands.send(command).is_err() {
                        log::debug!("a call press after the SDK shut down was dropped");
                    }
                }
                None => log::debug!("a call press before the SDK opened was dropped"),
            }
        }
        notice
    }

    /// Asks to wake when a ring on screen next goes by itself, or, while the pill, Picture alone
    /// or picture in picture shows who talked lately, when one of them goes.
    pub(super) fn schedule_call_wake(&mut self, tx: &mut Tx) {
        // The floating pill shows who talked lately; Picture alone and picture in picture keep
        // the most recent talker's corner camera until `Talkers`'s recency window runs out.
        let recent_shown = matches!(
            self.floating_pill(),
            Some(Pill::Call(call)) if call.problem.is_none()
        ) || self.call_viewer_alone()
            || self.floating_video_shown();
        let Some(at) = self.call.next_change(self.shown_account(), recent_shown) else {
            return;
        };
        let wait = at.saturating_duration_since((self.instants)());
        let wake_s = tx.clock() + wait.as_secs_f64();
        if self
            .calls
            .wake_s
            .is_some_and(|planned| planned > tx.clock() && planned <= wake_s)
        {
            return;
        }
        self.calls.wake_s = Some(wake_s);
        tx.wake_after(wait.max(Duration::from_millis(1)));
    }
}

/// The instant the call state reads its rings at: the real one in the app.
pub(super) fn now() -> Instant {
    Instant::now()
}
