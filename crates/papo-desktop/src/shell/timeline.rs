//! The shell's side of the timeline: which one the navigation shows, the
//! watches that keep each open one current, the history requests its rows
//! call for, and saving where the reader is.
//!
//! The timelines and their places are `Tabs`'; a timeline's own state is
//! `OpenTimeline`'s. Every post and answer names the timeline and the
//! opening it belongs to, and is dropped when that opening is gone.

use std::sync::Arc;
use std::time::Duration;

use eyeball_im::VectorDiff;
use papo_sdk::{ReadingPosition, Uuid};
use papo_sdk_ui::{Timeline, TimelineDirection, TimelineError, TimelinePage};
use rune::Tx;

use super::Shell;
use crate::tabs::{Opening, Showing};
use crate::timeline::anchor::Anchor;
use crate::timeline::watch::{Posted, Watch};
use crate::timeline::{OpenTimeline, Request, TimelineKey, scroll_to};

/// How long the reader's place must rest before it is saved, in seconds.
/// Hiding the timeline or closing the window saves it at once.
const SAVE_AFTER_S: f64 = 2.0;

impl Shell {
    /// The timeline the navigation shows: the selected server's account and
    /// its selected channel (a call channel's conversation too, §17).
    pub(super) fn wanted_timeline(&self) -> Option<TimelineKey> {
        if self.nav.direct_shown() {
            return self.wanted_direct_timeline();
        }
        let server = self.nav.selected()?;
        let account = server.account.as_ref()?.id;
        let channel = self.nav.selected_channel()?;
        if !server.channels.iter().any(|entry| entry.id == channel) {
            return None;
        }
        let channel = Uuid::parse_str(channel).ok()?;
        Some(TimelineKey { account, channel })
    }

    /// Shows the timeline the navigation now calls for: hides the one
    /// shown, saving its place, and opens or scrolls back to the next.
    /// Without `tx` (a handler that has none) a timeline shown again
    /// returns to its place on the next frame (`poll`).
    pub(crate) fn sync_timeline(&mut self, mut tx: Option<&mut Tx>) {
        self.sync_timeline_at(tx.as_deref_mut(), None);
        self.viewer_follows(tx);
    }

    /// [`Self::sync_timeline`], the timeline that shows taking `focus`
    /// (a window opened around a message, and that message's place)
    /// instead of opening at its own place: a search hit in another
    /// channel, which opens nothing at the reader's place first.
    pub(super) fn sync_timeline_at(
        &mut self,
        mut tx: Option<&mut Tx>,
        focus: Option<(Timeline, Anchor)>,
    ) {
        self.sync_composer();
        self.call_place_changed(self.wanted_timeline(), tx.as_deref_mut());
        if self.sdk.is_none() {
            return;
        }
        self.sync_last_place();
        let wanted = self.wanted_timeline();
        let Some(switch) = self
            .tabs
            .show(wanted, self.conversations.settings().open_at_newest)
        else {
            return;
        };
        self.conversation_left();
        self.timelines_follow_emojis();
        match tx.as_deref_mut() {
            Some(tx) => self.description_opened(tx),
            // No clock to time a strip by: the last channel's goes anyway.
            None => self.description = super::description::Description::default(),
        }
        if let Some(save) = switch.save {
            self.save_position(save.key, save.position);
        }
        match (switch.shown, focus) {
            (Showing::Nothing, _) => {}
            (Showing::Open(opening), None) => self.start_watch(opening),
            // The timeline takes the window as ⌛'s does, its place the
            // message's; the opening just made never starts.
            (Showing::Open(_) | Showing::Again, Some((window, at))) => {
                if let Some(opening) = wanted.and_then(|key| self.tabs.adopt(key, window, at)) {
                    self.start_watch(opening);
                }
            }
            // Without a `tx` the place stays pending for the next poll.
            (Showing::Again, None) => {
                if let Some(tx) = tx {
                    self.restore_shown(tx);
                }
            }
        }
    }

    /// Retires cached state and account-owned work when an account leaves the registry.
    pub(crate) fn retain_saved_accounts(&mut self) {
        let accounts: std::collections::HashSet<_> = self
            .nav
            .servers()
            .servers
            .iter()
            .flat_map(|server| server.accounts.iter().map(|account| account.id))
            .collect();
        self.pictures
            .retain_accounts(|account| accounts.contains(&account));
        if self
            .revealed
            .iter()
            .any(|key| !accounts.contains(&key.account))
        {
            Arc::make_mut(&mut self.revealed).retain(|key| accounts.contains(&key.account));
        }
        if self
            .own_sizes
            .keys()
            .any(|key| !accounts.contains(&key.account))
        {
            Arc::make_mut(&mut self.own_sizes).retain(|key, _| accounts.contains(&key.account));
        }
        let retired: Vec<_> = self
            .players
            .store
            .keys()
            .filter(|key| !accounts.contains(&key.account))
            .collect();
        for key in retired {
            let commands = self.players.store.close(key);
            self.run_player_commands(commands);
        }
        self.tabs
            .retain_accounts(|account| accounts.contains(&account));
        self.composer
            .retain_accounts(|account| accounts.contains(&account));
        // Their drafts went: their trays' copies stop.
        self.forget_lost_copies();
        self.draft_writes
            .retain_accounts(|account| accounts.contains(&account));
        // A removed account's panels go with it, though nothing showed.
        if self
            .search
            .as_ref()
            .is_some_and(|search| !accounts.contains(&search.account))
            && let Some(mut search) = self.search.take()
        {
            search.stop();
        }
        if self
            .pins_panel
            .is_some_and(|panel| !accounts.contains(&panel.key.account))
        {
            self.pins_panel = None;
        }
    }

    pub(super) fn start_watch(&self, opening: Opening) {
        let Some(sdk) = &self.sdk else {
            return;
        };
        let Opening {
            key,
            ticket,
            anchor,
            window,
            stopped,
        } = opening;
        let watch = Watch {
            key,
            ticket,
            anchor,
            window,
            offsets: Arc::clone(&self.local_time.offsets),
            apply: Shell::timeline_posted,
        };
        sdk.watch(move |client, updates| watch.run(client, updates, stopped));
    }

    /// A timeline's watch posted. Returns whether the view changed.
    pub(super) fn timeline_posted(
        &mut self,
        key: TimelineKey,
        ticket: u64,
        posted: Posted,
        tx: &mut Tx,
    ) -> bool {
        let shown = self.tabs.is_shown(key);
        let watched = self.window.shown() && !self.popup_shown();
        let Some(open) = self.tabs.get_mut(key, ticket) else {
            log::debug!("dropped a post from a closed timeline");
            return false;
        };
        let opened = matches!(posted, Posted::Opened(_));
        let pins = matches!(posted, Posted::Pins(_));
        match posted {
            Posted::Opened(window) => {
                open.opened(window);
                if shown && let Some(anchor) = open.take_restore() {
                    scroll_to(anchor, tx);
                }
            }
            Posted::Update(update) => {
                let reset = update
                    .diffs
                    .iter()
                    .any(|diff| matches!(diff, VectorDiff::Reset { .. }));
                let anchor = open.current_anchor();
                open.update(update, watched);
                // A reset replaces every row; the reader stays where they were.
                if reset && shown {
                    open.restore = Some(anchor);
                    if let Some(anchor) = open.take_restore() {
                        scroll_to(anchor, tx);
                    }
                }
            }
            Posted::Reading(overlay) => open.reading.overlay_changed(overlay),
            Posted::Resources(resources) => open.resources = Some(resources),
            Posted::PinsOpened(handle) => open.pins_handle = Some(handle),
            Posted::Pins(pins) => open.pins.set(pins, &open.items, &open.emojis),
            Posted::PinsFailed => open.pins.failed = true,
            Posted::Failed => open.phase = crate::timeline::Phase::Failed,
            Posted::Closed => open.phase = crate::timeline::Phase::Closed,
        }
        if shown {
            self.report_reading();
            // New or changed rows may hold media; a pin may too.
            self.want_media();
        }
        if opened {
            self.resolve_replies();
        }
        if pins {
            self.pins_changed(key);
        }
        shown
    }

    /// Scrolls the shown timeline back to its place, when one is pending
    /// and its rows are there. Returns whether it did.
    fn restore_shown(&mut self, tx: &mut Tx) -> bool {
        let place = self.tabs.shown_mut().and_then(OpenTimeline::take_restore);
        if let Some(place) = place {
            scroll_to(place, tx);
        }
        place.is_some()
    }

    /// Sends timeline `key`'s history requests, on its current window.
    pub(super) fn send_requests(&self, key: TimelineKey, requests: Vec<Request>) {
        if requests.is_empty() {
            return;
        }
        let (Some(sdk), Some(open)) = (&self.sdk, self.tabs.shown().filter(|open| open.key == key))
        else {
            return;
        };
        let (Some(handle), ticket) = (open.handle().cloned(), open.ticket) else {
            return;
        };
        for request in requests {
            let handle = handle.clone();
            sdk.watch(move |_client, updates| async move {
                let answer = answer(&handle, request).await;
                updates.send(move |shell: &mut Shell| shell.timeline_answered(key, ticket, answer));
            });
        }
    }

    /// A history request came back. After a success the rows last seen
    /// may call for the next page or gap, so those requests go too.
    /// Returns whether the view changed.
    fn timeline_answered(&mut self, key: TimelineKey, ticket: u64, answer: Answer) -> bool {
        let shown = self.tabs.is_shown(key);
        let Some(open) = self.tabs.get_mut(key, ticket) else {
            return false;
        };
        let (succeeded, changed) = match answer {
            Answer::Older(page) => {
                open.older_loaded(page.as_ref());
                (page.is_some(), false)
            }
            Answer::Newer(page) => {
                if open.newer_loaded(page.as_ref())
                    && let Some(opening) = self.tabs.reopen(key, ticket, None)
                {
                    log::debug!("a focused timeline reached the newest; reopening it live");
                    self.start_watch(opening);
                    return false;
                }
                (page.is_some(), false)
            }
            Answer::GapFilled(filled) => {
                open.gap_filled(filled);
                (filled, true)
            }
        };
        if succeeded && shown {
            let requests = self
                .tabs
                .get_mut(key, ticket)
                .map(OpenTimeline::requests_due)
                .unwrap_or_default();
            self.send_requests(key, requests);
        }
        changed
    }

    /// Saves where the shown timeline's reader is, when it moved since the
    /// last save.
    pub(crate) fn save_shown_position(&mut self) {
        let Some(open) = self.tabs.shown_mut() else {
            return;
        };
        let key = open.key;
        if let Some(place) = open.place_to_save() {
            self.save_position(key, place.to_saved());
        }
    }

    fn save_position(&self, key: TimelineKey, position: Option<ReadingPosition>) {
        let Some(sdk) = &self.sdk else {
            return;
        };
        // A save the window's closing asks for still lands: the exit fence
        // waits for it.
        sdk.finish(move |client| async move {
            let Ok(session) = client.session(key.account) else {
                return;
            };
            if let Err(error) = session.save_reading_position(key.channel, position).await {
                log::warn!("a reading position was not saved: {error}");
            }
        });
    }

    /// The window's poll: returns a timeline shown again to its place,
    /// sends a read report a popup that closed lets go, saves the reader's
    /// place once it has rested, saves drafts whose typing paused, ends a
    /// code block's "Copied", searches a search field whose text rested,
    /// and names the new day once one starts.
    /// Returns whether the view changed.
    pub(crate) fn poll(&mut self, clock_s: f64, tx: &mut Tx) -> bool {
        let navigated = self.notification_after_editor(tx);
        self.poll_composer(clock_s, tx);
        let restored = self.restore_shown(tx);
        self.report_reading();
        self.sync_seen_channel();
        if self.save_wake_s.is_some_and(|wake_s| wake_s <= clock_s) {
            self.save_wake_s = None;
            match self.save_due_s {
                Some(due_s) if due_s <= clock_s => {
                    self.save_due_s = None;
                    self.save_shown_position();
                }
                // Moved since this wake was asked for: wait out the rest.
                Some(due_s) => {
                    self.save_wake_s = Some(due_s);
                    tx.wake_after(Duration::from_secs_f64(due_s - clock_s));
                }
                None => {}
            }
        }
        let copied_ended = self.end_copied(clock_s) | self.poll_card_copied(clock_s);
        let new_day = self.follow_the_day(clock_s, tx);
        if new_day {
            // "today" and "2d" mean other days now.
            self.search_now();
            // The samples are dated from today.
            self.refresh_showroom();
        }
        let samples_moved = self.poll_samples();
        let flash_ended = self.poll_flash(clock_s);
        let description_ended = self.poll_description(clock_s, tx);
        let notice_ended =
            self.poll_notice(clock_s) | self.poll_microphone_test() | self.poll_tooltip(clock_s);
        let pill_ended =
            self.poll_saved_pill(clock_s) | self.release_unseen_order() | self.close_without_more();
        let ring_shown = self.poll_viewer_ring(clock_s);
        let video_clock = self.poll_videos(clock_s, tx)
            | self.poll_viewer_video(clock_s, tx)
            | self.poll_audio(clock_s, tx)
            | self.poll_trim_playing(tx)
            | self.poll_players(clock_s, tx)
            | self.poll_media(clock_s, tx);
        let list_closed = self.poll_reactions() | self.poll_emoji_picker(tx);
        let card_closed = self.poll_card();
        let members_watched = self.sync_members_watch() | self.server_emoji_follow();
        let searched = self.poll_search(clock_s) | self.poll_gif_search(clock_s, tx);
        let call_ticked = self.poll_call(clock_s, tx)
            | self.poll_call_videos(clock_s, tx)
            | self.poll_call_viewer(clock_s, tx)
            | self.poll_speaker(tx)
            | self.poll_call_places(tx)
            | self.poll_camera_test();
        restored
            || navigated
            || samples_moved
            || copied_ended
            || new_day
            || flash_ended
            || description_ended
            || notice_ended
            || pill_ended
            || ring_shown
            || video_clock
            || list_closed
            || card_closed
            || members_watched
            || searched
            || call_ticked
    }

    /// Keeps `today` current: checks once the local day should have ended,
    /// so "Today" and "Yesterday" move on at midnight. Returns whether the
    /// day changed.
    fn follow_the_day(&mut self, clock_s: f64, tx: &mut Tx) -> bool {
        if self.day_ends_s.is_some_and(|ends_s| ends_s > clock_s) {
            return false;
        }
        let today = self.local_time.today();
        let changed = std::mem::replace(&mut self.today, today) != today;
        let left_s = self.local_time.seconds_left_today();
        self.day_ends_s = Some(clock_s + left_s);
        tx.wake_after(Duration::from_secs_f64(left_s));
        changed
    }

    /// The window closes (to the tray or for good): the shown timeline's
    /// place, every unsaved draft, the settings waiting to be written and
    /// the window's size and state are saved now.
    /// A window already closed (to the tray, or by a quit's hook) saved
    /// its place and drafts then; only what may change since is written.
    pub(crate) fn window_closing(&mut self, tx: &mut Tx) {
        self.window_size_closing(tx);
        self.flush_settings();
        if self.window.presence == super::Presence::Closed {
            return;
        }
        self.save_shown_position();
        self.window_left(tx);
    }

    /// The reader's place moved: it is saved once it has rested for
    /// [`SAVE_AFTER_S`]. Each move pushes the due time on; one wake is
    /// outstanding at a time, and one that arrives early asks for the
    /// rest.
    pub(super) fn place_moved(&mut self, tx: &mut Tx) {
        let due_s = tx.clock() + SAVE_AFTER_S;
        self.save_due_s = Some(due_s);
        if self.save_wake_s.is_none() {
            self.save_wake_s = Some(due_s);
            tx.wake_after(Duration::from_secs_f64(SAVE_AFTER_S));
        }
    }

    pub(super) fn shown_timeline(&self, key: TimelineKey) -> Option<&OpenTimeline> {
        self.tabs.shown().filter(|open| open.key == key)
    }

    pub(super) fn shown_timeline_mut(&mut self, key: TimelineKey) -> Option<&mut OpenTimeline> {
        self.tabs.shown_mut().filter(|open| open.key == key)
    }
}

/// A history request's outcome.
enum Answer {
    Older(Option<TimelinePage>),
    Newer(Option<TimelinePage>),
    /// Whether the gap is gone: filled, or no longer in the window.
    GapFilled(bool),
}

async fn answer(handle: &Timeline, request: Request) -> Answer {
    match request {
        Request::Older => Answer::Older(page(handle.paginate(TimelineDirection::Older).await)),
        Request::Newer => Answer::Newer(page(handle.paginate(TimelineDirection::Newer).await)),
        Request::FillGap(gap) => Answer::GapFilled(match handle.fill_gap(&gap).await {
            Ok(_) | Err(TimelineError::StaleSnapshot) => true,
            Err(error) => {
                log::warn!("a gap in a timeline did not fill: {error}");
                false
            }
        }),
    }
}

fn page(result: Result<TimelinePage, TimelineError>) -> Option<TimelinePage> {
    result
        .inspect(|page| {
            log::debug!(
                "a timeline page brought {} messages (more: {})",
                page.message_count,
                page.has_more
            );
        })
        .inspect_err(|error| log::debug!("a timeline page did not load: {error}"))
        .ok()
}
