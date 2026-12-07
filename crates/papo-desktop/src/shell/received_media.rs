//! The shell's side of received media (`docs/design.md` §14.4, `docs/papo-desktop.md` §5):
//! which attachments the shown timeline draws (its visible rows and a few beside them), their
//! fetches through the SDK's cache and their decodes off the UI thread, which GIFs show enough
//! to animate, and the sizes of attachments this device sent. Running the reads and downloads
//! is `media_jobs`'; what is kept is `media_store`'s; presses are `media_presses`'.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use papo_sdk::{AccountId, Attachment, OperationKind, OutgoingSnapshot, Uuid};
use papo_sdk_ui::{
    AttachmentKind, HOST_HEIGHT_SHARE, MediaBounds, MediaSize, TimelineItem, media_box,
};
use rune::Tx;
use tokio::sync::watch;

use super::Shell;
use crate::audio_store::AudioKey;
use crate::avatar_photos::AvatarOwner;
use crate::design::{Lead, Look, MESSAGE_ROW_INSET, TIMELINE_INSET};
use crate::media_store::{Fetch, MediaKey, Want};
use crate::message_media::received::{MediaAt, MediaStyle, attachment_id, is_hidden, split};
use crate::video_store::VideoWant;

/// Rows beyond the visible ones, on each side, whose media load ahead of being seen.
const NEAR_ROWS: usize = 6;

/// The share of a GIF that must show for it to animate (§14.4: at least half).
const GIF_SHOWN_SHARE: f32 = 0.5;

/// Where the shown timeline's GIFs are, which one the pointer or keyboard is on, and the
/// cancellation/expiry handles for received-media fetches.
#[derive(Default)]
pub(crate) struct GifPlaces {
    /// Each GIF box's GIF and rect, by its place: the same GIF can show in two boxes.
    rects: HashMap<MediaAt, (MediaKey, [f32; 4])>,
    hovered: Option<MediaKey>,
    /// The system's reduced motion, as the view last saw it.
    reduced_motion: bool,
    /// Cancels each running received-media read or download: a read stops decoding, a download
    /// drops its SDK request (the SDK stops downloading once no request waits on it).
    pub(super) cancels: HashMap<(MediaKey, Fetch), watch::Sender<bool>>,
    /// Next window-clock wake scheduled for warm cache expiry.
    next_warm_expiry_s: Option<f64>,
    /// Set when media visibility or landed items change so `poll_media` re-scans once.
    warm_dirty: bool,
}

impl Shell {
    /// The largest box media take in the shown timeline (§14.4): the Image size setting, the
    /// content column, and 0.55 × the conversation's height.
    pub(super) fn media_bounds(&self, look: &Look) -> MediaBounds {
        self.bounds_at(self.conversations.settings().image_size, look)
    }

    /// The largest box a video takes in the shown timeline (§14.4, §14.9): the Video size, the
    /// content column, and 0.55 × the conversation's height.
    pub(super) fn video_bounds(&self, look: &Look) -> MediaBounds {
        self.bounds_at(self.conversations.settings().video_size, look)
    }

    /// The largest box a link card's picture or a provider's poster takes in the shown timeline
    /// (§15.7): Embed size, the content column, and 0.55 × the conversation's height.
    pub(super) fn embed_bounds(&self, look: &Look) -> MediaBounds {
        self.bounds_of(self.conversations.settings().embed_size.max_size_pt(), look)
    }

    /// The bounds of a size `setting` in the shown timeline.
    fn bounds_at(&self, setting: papo_sdk_ui::MediaSizeSetting, look: &Look) -> MediaBounds {
        self.bounds_of(setting.max_size_pt(), look)
    }

    /// The bounds of a setting's max width and height (`max_size_pt`) in the shown timeline.
    fn bounds_of(&self, max_size_pt: (u16, u16), look: &Look) -> MediaBounds {
        let [_, _, width_pt, height_pt] = self.conversation_rect;
        let spacing = look.row_spacing(self.message_layout());
        let lead_pt = match spacing.lead {
            Lead::Avatar(size_pt) => size_pt + spacing.lead_gap_pt,
            Lead::Gutter(width_pt) => width_pt + spacing.lead_gap_pt,
            Lead::None => 0.0,
        };
        let insets_pt = 2.0 * (look.space(TIMELINE_INSET) + look.space(MESSAGE_ROW_INSET));
        // Before the conversation is laid out its size is unknown: the setting alone bounds it.
        let known = |value: f32| if value > 0.0 { value } else { f32::INFINITY };
        MediaBounds::of_max_size(
            max_size_pt,
            known(width_pt - insets_pt - lead_pt),
            known(height_pt) * HOST_HEIGHT_SHARE,
        )
    }

    /// What received media in the shown timeline draw with; `reduced_motion` as the system asks.
    pub(super) fn media_style(&self, look: &Look, reduced_motion: bool) -> MediaStyle {
        MediaStyle {
            view: self.media.view(),
            bounds: self.media_bounds(look),
            own_sizes: Arc::clone(&self.own_sizes),
            saves: self.saves.views(),
            reduced_motion,
            interactive: true,
            surface: crate::message_media::received::MediaSurface::Timeline,
            revealed: Arc::clone(&self.revealed),
            viewing: self.viewer.as_ref().map(|viewer| viewer.at),
            video_bounds: self.video_bounds(look),
            embed_bounds: self.embed_bounds(look),
            previews: self.conversations.settings().link_previews,
            videos: self.videos.view(),
            video_surfaces: self.videos.surfaces(),
            video_attention: self.videos.attention,
            video_volume_open: self.videos.volume_open,
            video_volume: self.videos.volume.get(),
            audio: self.audio.store.view(),
            audio_hover: self.audio.hover,
            players: self.players.view(self.players.store.viewer()),
            favorite_gifs: self
                .tabs
                .shown()
                .map(|open| self.favorite_gifs(open.key.account))
                .unwrap_or_default(),
        }
    }

    /// The shown timeline's rows moved: its visible and near pictures are wanted, everything
    /// else may go.
    pub(super) fn want_media(&mut self) {
        // Sizes are the same in every theme.
        let look = self.look(false);
        let mut audio = Vec::new();
        // Your messages the timeline shows sent before their queue said so.
        let mut sent_audio = Vec::new();
        // The messages whose media show: the conversation's visible and near rows, then the
        // open pins' and the search results' whole messages (§10: media included), whose
        // videos show their first frame only (they play in the conversation).
        let mut shown: Vec<(Arc<papo_sdk::Message>, bool)> = Vec::new();
        let account = self.tabs.shown().map(|open| open.key.account);
        if let Some(open) = self.tabs.shown() {
            let visible = visible_span(open);
            let from = visible.start.saturating_sub(NEAR_ROWS);
            let to = (visible.end + NEAR_ROWS).min(open.items.len());
            for item in open.items.iter().skip(from).take(to.saturating_sub(from)) {
                // Your unsent message's audio plays as a sent one's does.
                if let TimelineItem::LocalEcho { operation, .. } = item.as_ref() {
                    sent_audio.extend(self.sent_audio(open.key.account, operation));
                    audio.extend(self.unsent_audio_wanted(open.key.account, operation));
                }
                if let TimelineItem::Message { message, .. } = item.as_ref() {
                    shown.push((Arc::clone(message), false));
                }
            }
            let pins_open = self
                .pins_panel
                .as_ref()
                .is_some_and(|panel| panel.key == open.key);
            if pins_open && let Some(pins) = open.pins.list() {
                shown.extend(pins.iter().map(|pin| (Arc::clone(&pin.message), true)));
            }
        }
        shown.extend(self.search_results_on_screen(account));
        let mut wants = Vec::new();
        let mut videos = Vec::new();
        if let Some(account) = account {
            self.want_shown_avatars(account, &shown);
            self.media_of_shown(
                account,
                &shown,
                &look,
                (&mut wants, &mut videos, &mut audio),
            );
            self.want_gif_tiles(&mut wants);
        }
        // The sample rows a preview or the showroom shows, under their own account.
        let samples = self.shown_sample_messages();
        if !samples.is_empty() {
            let account = crate::showroom::account();
            self.media_of_shown(
                account,
                &samples,
                &look,
                (&mut wants, &mut videos, &mut audio),
            );
        }
        self.want_videos(videos);
        for (from, to) in sent_audio {
            self.audio_sent(from, to);
        }
        self.want_audio(audio);
        let wanted: HashSet<MediaKey> = wants.iter().map(|want| want.key).collect();
        self.gif_places
            .rects
            .retain(|_, (key, _)| wanted.contains(key));
        let jobs = self.media.want(wants);
        self.cancel_obsolete_media_jobs();
        self.mark_warm_dirty();
        self.run_media_jobs(jobs);
        self.want_emoji();
    }

    /// What `shown` (`account`'s messages, each with whether only its still shows) want of
    /// pictures, videos and audio, added to `wants`.
    fn media_of_shown(
        &mut self,
        account: AccountId,
        shown: &[(Arc<papo_sdk::Message>, bool)],
        look: &Look,
        (wants, videos, audio): (&mut Vec<Want>, &mut Vec<VideoWant>, &mut Vec<AudioKey>),
    ) {
        let bounds = self.media_bounds(look);
        let video_bounds = self.video_bounds(look);
        let scale = self.scale;
        for (message, still) in shown {
            let attachments = message.attachments.as_deref().unwrap_or_default();
            audio.extend(super::audio::audio_wanted(account, attachments));
            wants.extend(pictures_wanted(
                account,
                attachments,
                &self.own_sizes,
                &self.revealed,
                bounds,
                scale,
            ));
            videos.extend(super::videos::videos_wanted(
                attachments,
                &super::videos::Wanting {
                    account,
                    own_sizes: &self.own_sizes,
                    revealed: &self.revealed,
                    bounds: video_bounds,
                    album_bounds: bounds,
                    scale,
                    still: *still,
                },
            ));
        }
        let (pictures, clips) = self.previews_wanted(account, shown, look);
        wants.extend(pictures);
        videos.extend(clips);
    }

    /// Marks the warm received-media expiry schedule dirty so `poll_media` re-scans once.
    pub(super) fn mark_warm_dirty(&mut self) {
        self.gif_places.next_warm_expiry_s = None;
        self.gif_places.warm_dirty = true;
    }

    /// Signals cancellation for in-flight media jobs whose row or GIF left view, freeing their
    /// decode work early when scrolled past.
    fn cancel_obsolete_media_jobs(&mut self) {
        let obsolete = self.media.obsolete_in_flight();
        for key in obsolete {
            if let Some(cancel) = self.gif_places.cancels.remove(&key) {
                cancel.send_replace(true);
            }
        }
    }

    /// Expires idle warm received-media stills and animations past their TTLs and schedules a
    /// single wake for the next entry due.
    pub(super) fn poll_media(&mut self, clock_s: f64, tx: &mut Tx) -> bool {
        if !clock_s.is_finite() {
            return false;
        }
        if !self.gif_places.warm_dirty
            && self
                .gif_places
                .next_warm_expiry_s
                .is_none_or(|due| clock_s < due)
        {
            return false;
        }
        self.gif_places.warm_dirty = false;
        let (evicted, next_due_s) = self.media.expire_warm(clock_s);
        self.gif_places.next_warm_expiry_s = next_due_s;
        if let Some(due_s) = next_due_s {
            let wait_s = (due_s - clock_s).clamp(0.05, 86_400.0);
            tx.wake_after(Duration::from_secs_f64(wait_s));
        }
        evicted
    }

    /// The GIF tab's tiles near its list join `wants`, each fetched from its address.
    fn want_gif_tiles(&mut self, wants: &mut Vec<Want>) {
        for (want, source) in self.gif_tiles_wanted() {
            self.relayed.insert(want.key, source);
            wants.push(want);
        }
    }

    /// A hidden (sensitive) picture is revealed: it shows, and stays shown this run. Its
    /// picture is asked for at its full size now.
    pub(super) fn reveal(&mut self, key: MediaKey) {
        if Arc::make_mut(&mut self.revealed).insert(key) {
            self.want_media();
        }
    }

    /// GIF `key`'s box at `at` is at `rect`; which GIFs animate may change.
    fn gif_moved(
        &mut self,
        at: MediaAt,
        key: MediaKey,
        rect: [f32; 4],
        reduced_motion: bool,
    ) -> bool {
        self.gif_places.rects.insert(at, (key, rect));
        self.gif_places.reduced_motion = reduced_motion;
        self.show_gifs()
    }

    /// The top and bottom of the shown timeline's viewport that its rows show in, in window
    /// points; none while no timeline shows.
    pub(super) fn timeline_span(&self) -> Option<(f32, f32)> {
        self.tabs
            .shown()
            .and_then(|open| open.tracker.shown_span_pt())
    }

    /// The GIFs showing enough to animate, most shown first, to the store. Returns whether any
    /// started or stopped animating.
    pub(super) fn show_gifs(&mut self) -> bool {
        let animate = self
            .conversations
            .settings()
            .animates_gifs(self.gif_places.reduced_motion);
        let hovered = self.gif_places.hovered;
        let mut showing: Vec<(f32, MediaKey)> = Vec::new();
        // The conversation's GIFs by its viewport, the sample rows' by theirs.
        let (samples, conversation): (Vec<_>, Vec<_>) = self
            .gif_places
            .rects
            .values()
            .copied()
            .partition(|(key, _)| crate::showroom::is_sample(key.account));
        let spans = [
            (conversation, self.timeline_span()),
            (samples, self.shown_sample_span()),
        ];
        for (places, span) in spans {
            if let Some(edges) = span {
                showing.extend(shown_gifs(places, edges, |key| {
                    animate || hovered == Some(key)
                }));
            }
        }
        // The GIF tab's tiles that show, as the conversation's do.
        showing.extend(self.gif_tiles_showing(animate));
        showing.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.order().cmp(&b.1.order())));
        let before = self.media.view();
        let jobs = self
            .media
            .show_gifs(showing.into_iter().map(|(_, key)| key).collect());
        self.cancel_obsolete_media_jobs();
        self.mark_warm_dirty();
        self.run_media_jobs(jobs);
        let after = self.media.view();
        self.gif_places
            .rects
            .values()
            .any(|(key, _)| before.animates(*key) != after.animates(*key))
    }

    /// The pointer or keyboard came to (or left) GIF `key`.
    fn gif_hovered(&mut self, key: MediaKey, on: bool, reduced_motion: bool) -> bool {
        self.gif_places.reduced_motion = reduced_motion;
        if on {
            self.gif_places.hovered = Some(key);
        } else if self.gif_places.hovered == Some(key) {
            self.gif_places.hovered = None;
        }
        self.show_gifs()
    }

    /// Account `account`'s queue changed: an unsent message that was just sent leaves the
    /// sizes this device read from its files, so the received message is drawn at the same
    /// size and its row keeps its height (§9).
    pub(super) fn keep_own_sizes(&mut self, account: AccountId, outgoing: &OutgoingSnapshot) {
        for operation in &outgoing.operations {
            if operation.state != papo_sdk::OperationState::Sent {
                continue;
            }
            let (OperationKind::Message(_), Some(sent)) =
                (operation.kind.as_ref(), operation.message.as_deref())
            else {
                continue;
            };
            let Some(entry) = self.unsent.get(operation.id) else {
                continue;
            };
            let received = sent.attachments.as_deref().unwrap_or_default();
            if received.len() != entry.files.len() {
                continue;
            }
            for (attachment, file) in received.iter().zip(entry.files.iter()) {
                if let Some(id) = attachment_id(attachment)
                    && file.media_size != MediaSize::of(attachment)
                    && !self
                        .own_sizes
                        .contains_key(&MediaKey::attachment(account, id))
                {
                    Arc::make_mut(&mut self.own_sizes)
                        .insert(MediaKey::attachment(account, id), file.media_size);
                }
            }
        }
        if self.own_sizes.len() > 512 {
            // Keep every outstanding receipt and the displayed timeline at its measured size.
            // All other geometry can be read from the received attachment on demand.
            let mut held = HashSet::new();
            let accounts = self
                .activity
                .iter()
                .filter(|(other, _)| **other != account)
                .filter_map(|(other, activity)| Some((*other, activity.outgoing.as_deref()?)))
                .chain(std::iter::once((account, outgoing)));
            for (by, snapshot) in accounts {
                for message in snapshot
                    .operations
                    .iter()
                    .filter_map(|op| op.message.as_deref())
                {
                    held.extend(
                        message
                            .attachments
                            .iter()
                            .flatten()
                            .filter_map(attachment_id)
                            .map(|id| MediaKey::attachment(by, id)),
                    );
                }
            }
            if let Some(open) = self.tabs.shown() {
                for item in &open.items {
                    if let TimelineItem::Message { message, .. } = item.as_ref() {
                        held.extend(
                            message
                                .attachments
                                .iter()
                                .flatten()
                                .filter_map(attachment_id)
                                .map(|id| MediaKey::attachment(open.key.account, id)),
                        );
                    }
                }
            }
            if self.own_sizes.keys().any(|key| !held.contains(key)) {
                Arc::make_mut(&mut self.own_sizes).retain(|key, _| held.contains(key));
            }
        }
    }
}

/// Where `open`'s visible rows are in its items now: around the rows visible at the last
/// report, found by ID, since a page arriving above moves every index without a new report;
/// the reported range before any row is known.
impl Shell {
    /// The whole messages of `account`'s search results on screen, which show their videos'
    /// first frame only. Only those: the panel keeps up to 32 whole messages.
    fn search_results_on_screen(
        &self,
        account: Option<AccountId>,
    ) -> Vec<(Arc<papo_sdk::Message>, bool)> {
        let Some(search) = self
            .search
            .as_ref()
            .filter(|search| Some(search.account) == account)
        else {
            return Vec::new();
        };
        let on_screen: Vec<Uuid> = match &search.found {
            super::search::Found::Ready(results) => {
                let range = search.hydrated.visible();
                results
                    .items()
                    .iter()
                    .skip(range.start)
                    .take(range.len())
                    .map(|item| item.id())
                    .collect()
            }
            _ => Vec::new(),
        };
        search
            .hydrated
            .messages(on_screen)
            .map(|message| (Arc::clone(message), true))
            .collect()
    }

    /// The avatars `shown` messages draw, and the near rows' reply lines, as `account` sees
    /// them; yours too, for what you send.
    fn want_shown_avatars(&mut self, account: AccountId, shown: &[(Arc<papo_sdk::Message>, bool)]) {
        let mut originals = Vec::new();
        if let Some(open) = self.tabs.shown() {
            let visible = visible_span(open);
            let from = visible.start.saturating_sub(NEAR_ROWS);
            let to = (visible.end + NEAR_ROWS).min(open.items.len());
            for item in open.items.iter().skip(from).take(to.saturating_sub(from)) {
                if let TimelineItem::Message {
                    reply: Some(papo_sdk_ui::ReplyOriginal::Held { message, .. }),
                    ..
                } = item.as_ref()
                {
                    originals.push(Arc::clone(message));
                }
            }
        }
        let authors = shown
            .iter()
            .map(|(message, _)| message)
            .chain(&originals)
            .filter_map(|message| AvatarOwner::of_message(message));
        let authors: HashSet<AvatarOwner> = authors.chain([account.user().into()]).collect();
        self.want_avatars(account, authors);
    }
}

pub(super) fn visible_span(open: &crate::timeline::OpenTimeline) -> std::ops::Range<usize> {
    let ids = open.tracker.visible_ids();
    let places: Vec<usize> = open
        .items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| match item.as_ref() {
            TimelineItem::Message { id, .. } if ids.contains(id) => Some(index),
            _ => None,
        })
        .collect();
    match (places.iter().min(), places.iter().max()) {
        (Some(first), Some(last)) => *first..*last + 1,
        _ => open.visible_rows(),
    }
}

/// The GIFs among `places` (each box's GIF and rect) that show at least [`GIF_SHOWN_SHARE`]
/// between the edges `(top_pt, bottom_pt)`, each with its best box's share, those `animates`
/// lets play. A GIF in two boxes plays while either shows enough.
pub(super) fn shown_gifs(
    places: impl IntoIterator<Item = (MediaKey, [f32; 4])>,
    (top_pt, bottom_pt): (f32, f32),
    animates: impl Fn(MediaKey) -> bool,
) -> Vec<(f32, MediaKey)> {
    let mut best: HashMap<MediaKey, f32> = HashMap::new();
    for (key, rect) in places {
        if !animates(key) {
            continue;
        }
        let shown = shown_share(rect, top_pt, bottom_pt);
        let share = best.entry(key).or_insert(0.0);
        *share = share.max(shown);
    }
    best.into_iter()
        .filter(|(_, shown)| *shown >= GIF_SHOWN_SHARE)
        .map(|(key, shown)| (shown, key))
        .collect()
}

/// The share of `rect`'s height between `top_pt` and `bottom_pt`.
pub(super) fn shown_share(rect: [f32; 4], top_pt: f32, bottom_pt: f32) -> f32 {
    let [_, y, _, height] = rect;
    if height <= 0.0 {
        return 0.0;
    }
    let shown = (y + height).min(bottom_pt) - y.max(top_pt);
    (shown / height).clamp(0.0, 1.0)
}

/// What a message's pictures want: whether each has a thumbnail, the box it draws in (its album
/// cell, cropped to fill, or its own box) and its kind. Only the cells an album draws are
/// wanted, each decoded at the long side its box needs at its shape.
fn pictures_wanted(
    account: AccountId,
    attachments: &[Attachment],
    own_sizes: &HashMap<MediaKey, MediaSize>,
    revealed: &HashSet<MediaKey>,
    bounds: MediaBounds,
    scale: f32,
) -> Vec<Want> {
    let (pictures, _) = split(attachments);
    let album = papo_sdk_ui::AlbumLayout::for_count(pictures.len());
    let shown = album.map_or(pictures.len(), papo_sdk_ui::AlbumLayout::shown);
    let cells = album.map(|layout| layout.cells(layout.album_box(bounds)));
    pictures
        .iter()
        .take(shown)
        .enumerate()
        .filter_map(|(place, index)| {
            let attachment = &attachments[*index];
            let id = attachment_id(attachment)?;
            let size = own_sizes
                .get(&MediaKey::attachment(account, id))
                .copied()
                .unwrap_or_else(|| MediaSize::of(attachment));
            let drawn = match cells.as_ref().and_then(|cells| cells.get(place)) {
                Some(cell) => papo_sdk_ui::MediaBox {
                    width_pt: cell.width_pt,
                    height_pt: cell.height_pt,
                    fit: papo_sdk_ui::MediaFit::Fill,
                },
                None => media_box(size, bounds),
            };
            let box_px = papo_sdk_ui::needed_long_px(
                drawn.width_pt,
                drawn.height_pt,
                drawn.fit,
                papo_sdk_ui::aspect_of(size),
                scale,
            );
            Some(Want {
                key: MediaKey::attachment(account, id),
                thumbnail: attachment.thumbnail_id.is_some(),
                drawn,
                scale,
                hidden: is_hidden(account, attachment, revealed),
                box_pt: box_px / scale,
                box_px,
                gif: AttachmentKind::of(attachment) == AttachmentKind::Gif,
            })
        })
        .collect()
}

impl crate::message_media::received::MediaHost for Shell {
    fn gif_star_pressed(&mut self, at: MediaAt, tx: &mut Tx) {
        let Some(gif) = self.media_gif(at) else {
            return;
        };
        self.toggle_gif_favorite(at.account, gif, tx);
    }

    fn media_press(
        &mut self,
        at: MediaAt,
        press: crate::message_media::received::MediaPress,
        tx: &mut Tx,
    ) {
        self.worked_on(at.surface);
        self.press_media(at, press, tx);
    }

    fn media_moved(
        &mut self,
        at: MediaAt,
        key: MediaKey,
        rect: [f32; 4],
        reduced_motion: bool,
        tx: &mut Tx,
    ) {
        if !self.gif_moved(at, key, rect, reduced_motion) {
            tx.live_only();
        }
    }

    fn media_hovered(&mut self, key: MediaKey, on: bool, reduced_motion: bool, tx: &mut Tx) {
        if !self.gif_hovered(key, on, reduced_motion) {
            tx.live_only();
        }
    }

    fn saved_pill_shown(&mut self, tx: &mut Tx) {
        self.saved_pill_show(tx);
    }

    fn video_press(
        &mut self,
        at: MediaAt,
        key: MediaKey,
        press: crate::message_media::video::VideoPress,
        tx: &mut Tx,
    ) {
        self.worked_on(at.surface);
        self.press_video(at, key, press, tx);
    }

    fn video_moved(&mut self, key: MediaKey, rect: [f32; 4], reduced_motion: bool, tx: &mut Tx) {
        if !Shell::video_moved(self, key, rect, reduced_motion) {
            tx.live_only();
        }
    }

    fn video_attention(&mut self, key: MediaKey, on: bool, tx: &mut Tx) {
        let before = self.videos.attention;
        if on {
            self.videos.attention = Some(key);
        } else if self.videos.attention == Some(key) {
            self.videos.attention = None;
        }
        if self.videos.attention == before {
            tx.live_only();
        } else {
            // The bar's seek bar moves by quarter seconds, the rest by seconds.
            self.videos.next_clock_s = None;
        }
    }

    fn audio_press(
        &mut self,
        at: MediaAt,
        key: AudioKey,
        press: crate::message_media::audio::AudioPress,
        tx: &mut Tx,
    ) {
        // The pointer passing over a waveform is no work: an opened pin or result stays open.
        if !matches!(press, crate::message_media::audio::AudioPress::Hover(_)) {
            self.worked_on(at.surface);
        }
        self.press_audio(at, key, press, tx);
    }

    fn video_volume_open(&mut self, key: MediaKey, on: bool, tx: &mut Tx) {
        let before = self.videos.volume_open;
        if on {
            self.videos.volume_open = Some(key);
        } else if self.videos.volume_open == Some(key) {
            self.videos.volume_open = None;
        }
        if self.videos.volume_open == before {
            tx.live_only();
        }
    }
}

#[cfg(test)]
mod tests {
    //! How much of a box shows between the pills, and which GIFs play by it.

    use super::shown_share;
    use crate::media_store::MediaKey;

    #[test]
    fn a_gif_in_two_boxes_plays_while_either_shows_enough() {
        let account = papo_sdk::AccountId::new(
            papo_sdk::ServerAddress::parse("https://gif.invalid")
                .unwrap()
                .id(),
            papo_sdk::Uuid::nil(),
        );
        // The same GIF sent twice: one embed, so one key, in two boxes.
        let gif = MediaKey::embed_picture(account, papo_sdk::Uuid::from_u128(7), "r");
        let places = [
            (gif, [0.0, 100.0, 100.0, 100.0]),
            (gif, [0.0, 900.0, 100.0, 100.0]),
        ];
        let shown = super::shown_gifs(places, (0.0, 600.0), |_| true);
        assert_eq!(shown, [(1.0, gif)], "the box on screen keeps it playing");
        let hidden = [
            (gif, [0.0, 700.0, 100.0, 100.0]),
            (gif, [0.0, 900.0, 100.0, 100.0]),
        ];
        assert_eq!(
            super::shown_gifs(hidden, (0.0, 600.0), |_| true),
            Vec::new()
        );
    }

    #[test]
    fn the_share_of_a_box_between_the_edges() {
        assert!((shown_share([0.0, 100.0, 10.0, 100.0], 0.0, 500.0) - 1.0).abs() < 1e-6);
        assert!((shown_share([0.0, 450.0, 10.0, 100.0], 0.0, 500.0) - 0.5).abs() < 1e-6);
        assert!(shown_share([0.0, 600.0, 10.0, 100.0], 0.0, 500.0).abs() < 1e-6);
        assert!(shown_share([0.0, 0.0, 10.0, 0.0], 0.0, 500.0).abs() < 1e-6);
    }
}
