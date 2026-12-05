//! The shell's side of custom emoji (`docs/design.md` §9, Emoji): each account's catalog as
//! content resolves against it, the emoji the shown views name (the conversation's rows near
//! the view and their replies, the open pins, the search results on screen, the field), which
//! of them move (all with Animate GIFs and emoji on, §14.4; with it off, those of the message
//! pointed at, the picker's cell and the suggestion chosen), and their images fetched through
//! the SDK's media store and decoded off the UI thread (`emoji_decode`).
//!
//! What is kept and asked for is `emoji_images`'; the catalog and the image bytes are the SDK's.

use std::collections::BTreeSet;
use std::sync::Arc;

use papo_sdk::OutgoingSnapshot;
use papo_sdk::{AccountId, CustomEmoji, EmojiCatalog, Uuid};
use papo_sdk_ui::message_content::CustomEmojis;
use papo_sdk_ui::operations::ReactionEmoji;
use papo_sdk_ui::{EmojiSuggestion, TimelineItem, reaction_chips};

use super::Shell;
use super::emoji_decode;
use crate::composer::picker::Choice;
use crate::emoji_images::{EmojiFailure, EmojiFetch, EmojiJob, EmojiLooks};
use crate::timeline::content::custom_emoji_ids;
use crate::timeline::{OpenTimeline, TimelineKey};

/// Rows past the visible ones whose emoji are fetched too, so a short scroll finds them drawn.
const NEAR_ROWS: usize = 12;

/// The custom emoji the views of an account name, those only in rows just off screen (fetched
/// so a short scroll finds them drawn, but not moving), and those drawn moving whatever Animate
/// GIFs and emoji says (pointed at).
#[derive(Default)]
struct Shown {
    ids: BTreeSet<Uuid>,
    off_screen: BTreeSet<Uuid>,
    pointed: BTreeSet<Uuid>,
}

impl Shell {
    /// Account `account`'s custom emoji as content resolves against them; none before its
    /// catalog is posted.
    pub(crate) fn custom_emojis(&self, account: AccountId) -> CustomEmojis {
        self.activity
            .get(&account)
            .map(|activity| activity.custom.clone())
            .unwrap_or_default()
    }

    /// Account `account`'s catalog, when posted.
    pub(super) fn catalog(&self, account: AccountId) -> Option<&Arc<EmojiCatalog>> {
        self.activity.get(&account)?.emojis.as_ref()
    }

    /// Whether animated emoji move wherever they show: Animate GIFs and emoji, which follows
    /// the system's reduced motion until set.
    pub(crate) fn emoji_moving(&self) -> bool {
        self.conversations
            .settings()
            .animates_gifs(self.system_reduced_motion.get())
    }

    /// What every emoji draws as now: animated ones moving when [`Self::emoji_moving`]. A view
    /// that plays what is pointed at makes its own [`EmojiLooks::moving`].
    pub(crate) fn emoji_looks(&self) -> EmojiLooks {
        self.emoji_images.looks().moving(self.emoji_moving())
    }

    /// Account `account`'s catalog changed: its open timelines, the search over it and the
    /// field resolve against the new one, and its emoji are asked for.
    pub(super) fn custom_emojis_changed(&mut self, account: AccountId) {
        self.timelines_follow_emojis();
        let emojis = self.custom_emojis(account);
        if let Some(search) = self
            .search
            .as_mut()
            .filter(|search| search.account == account)
            && let super::search::Found::Ready(results) = &mut search.found
        {
            results.set_custom_emojis(&emojis);
        }
        // A draft restored before the catalog arrived binds its `:name:` now.
        if let Some(key) = self.composer.shown().map(|(key, _)| key)
            && key.account == account
        {
            self.composer.bind_emojis(key, &emojis, false);
        }
        self.emoji_picker_catalog_changed(account);
        // `:` suggestions typed before the catalog arrived take its emoji now.
        self.refresh_picker();
        self.want_emoji();
    }

    /// Every open timeline resolves against its account's current emoji.
    pub(super) fn timelines_follow_emojis(&mut self) {
        let accounts: Vec<AccountId> = self.tabs.open_accounts().collect();
        for account in accounts {
            let emojis = self.custom_emojis(account);
            for open in self.tabs.of_account_mut(account) {
                open.set_emojis(emojis.clone());
            }
        }
    }

    /// Message `message` of timeline `key` was pointed at or let go: with Animate GIFs and
    /// emoji off, its animated emoji start or stop. Returns whether the view changes (it names
    /// a custom emoji).
    pub(super) fn pointed_emoji_changed(&mut self, key: TimelineKey, message: Uuid) -> bool {
        if self.emoji_moving() {
            return false;
        }
        let Some(open) = self.tabs.shown().filter(|open| open.key == key) else {
            return false;
        };
        let outgoing = self.outgoing(key.account);
        let mut ids = BTreeSet::new();
        for (item, _) in near_items(open) {
            if item_id(item) == Some(message) {
                item_emoji(open, item, &outgoing, &mut ids);
            }
        }
        // Its hover bar's quick reactions too.
        ids.extend(self.quick_custom(key.account));
        let animated = ids.iter().any(|id| {
            self.emoji_images
                .is_animated(crate::emoji_images::EmojiKey {
                    account: key.account,
                    id: *id,
                })
        });
        if !animated {
            return false;
        }
        self.want_emoji();
        true
    }

    /// The pointer or the keyboard moved in the picker or the suggestions: with Animate GIFs
    /// and emoji off, what it is on plays, so its animation is asked for.
    pub(super) fn emoji_pointer_moved(&mut self) {
        if !self.emoji_moving() {
            self.want_emoji();
        }
    }

    /// The custom emoji among account `account`'s quick reactions.
    fn quick_custom(&self, account: AccountId) -> Vec<Uuid> {
        self.quick_reactions(account)
            .iter()
            .filter_map(|emoji| match emoji {
                ReactionEmoji::Custom(id) => Some(*id),
                ReactionEmoji::Unicode(_) => None,
            })
            .collect()
    }

    /// Asks for the images of the custom emoji the shown views name, and the animations of
    /// those drawn moving. Returns whether a view draws something else now (an emoji its
    /// catalog no longer has shows its name).
    pub(super) fn want_emoji(&mut self) -> bool {
        // Without the SDK nothing could be fetched: nothing is asked, so nothing waits.
        if self.sdk.is_none() {
            return false;
        }
        let shown = self.tabs.shown().map(|open| open.key.account);
        // One pass for every account shown, so none lets go of what another's views want.
        self.emoji_images.begin_pass();
        let mut changed = false;
        if let Some(account) = shown {
            let wanted = self.shown_emoji(account);
            changed |= self.want_emoji_of(account, &wanted);
        }
        // Server settings' Emoji page for another account than the conversation's.
        if let Some(account) = self
            .server_emoji_account()
            .filter(|account| Some(*account) != shown)
        {
            let wanted = Shown {
                ids: self.server_emoji_shown(account),
                ..Shown::default()
            };
            changed |= self.want_emoji_of(account, &wanted);
        }
        changed
    }

    /// Asks for the images of `account`'s emoji `shown`; returns whether a view draws
    /// something else now.
    fn want_emoji_of(&mut self, account: AccountId, shown: &Shown) -> bool {
        let Some(catalog) = self.catalog(account).cloned() else {
            return false;
        };
        let (known, unknown): (Vec<Uuid>, Vec<Uuid>) =
            shown.ids.iter().partition(|id| catalog.get(**id).is_some());
        let changed = self.emoji_images.unknown(account, unknown);
        let wanted: Vec<&CustomEmoji> = known.iter().filter_map(|id| catalog.get(*id)).collect();
        let all_moving = self.emoji_moving();
        let jobs = self.emoji_images.want(account, wanted, |id| {
            shown.pointed.contains(&id) || (all_moving && !shown.off_screen.contains(&id))
        });
        self.run_emoji_jobs(jobs);
        changed
    }

    /// The custom emoji the views of `account` name now.
    fn shown_emoji(&self, account: AccountId) -> Shown {
        let mut shown = Shown::default();
        if let Some(open) = self.tabs.shown() {
            let outgoing = self.outgoing(account);
            let pointed: Vec<Uuid> = self.content.pointed(open.key).collect();
            for (item, on_screen) in near_items(open) {
                if item_id(item).is_some_and(|id| pointed.contains(&id)) {
                    item_emoji(open, item, &outgoing, &mut shown.pointed);
                }
                let into = if on_screen {
                    &mut shown.ids
                } else {
                    &mut shown.off_screen
                };
                item_emoji(open, item, &outgoing, into);
            }
            // The hover bar of a message pointed at plays its quick reactions.
            if !pointed.is_empty() {
                shown.pointed.extend(self.quick_custom(account));
            }
            let pins_open = self
                .pins_panel
                .as_ref()
                .is_some_and(|panel| panel.key == open.key);
            if pins_open && let Some(pins) = open.pins.list() {
                for pin in pins {
                    shown.ids.extend(custom_emoji_ids(&pin.content));
                }
            }
        }
        if let Some(search) = self
            .search
            .as_ref()
            .filter(|search| search.account == account)
            && let super::search::Found::Ready(results) = &search.found
        {
            let range = search.hydrated.visible();
            for item in results.items().iter().skip(range.start).take(range.len()) {
                shown.ids.extend(custom_emoji_ids(&item.content));
            }
        }
        // The `:` suggestions' rows; the chosen one plays.
        if let Some(picker) = self.composer.picker() {
            shown.ids.extend(picker.custom_emoji());
            if let Some(Choice::Emoji(EmojiSuggestion::Custom(emoji))) = picker.chosen() {
                shown.pointed.insert(emoji.id);
            }
        }
        // The picker's cells on screen; the one under the pointer or the keyboard plays.
        if let Some(picker) = self
            .emoji_picker()
            .filter(|picker| picker.target.key().account == account)
        {
            shown.ids.extend(picker.shown_custom());
            shown.pointed.extend(picker.previewed_custom());
        }
        // The hover bar's, the strip's and the menu's quick reactions.
        shown.ids.extend(self.quick_custom(account));
        shown.ids.extend(self.composer.emoji_ids());
        shown.ids.extend(self.composer_reply_emoji());
        // Server settings' Emoji page.
        shown.ids.extend(self.server_emoji_shown(account));
        // What is pointed at is shown: its images are asked for with the rest. An emoji also
        // on screen elsewhere is not off screen.
        shown.ids.extend(shown.pointed.iter().copied());
        shown.off_screen.retain(|id| !shown.ids.contains(id));
        shown.ids.extend(shown.off_screen.iter().copied());
        shown
    }

    /// The custom emoji of the original the composer's reply bar names.
    fn composer_reply_emoji(&self) -> Vec<Uuid> {
        let Some((key, draft)) = self.composer.shown() else {
            return Vec::new();
        };
        let Some(reply) = draft.mode.reply() else {
            return Vec::new();
        };
        let open = self.tabs.shown().filter(|open| open.key == key);
        match crate::timeline::replies::reply_text(open, reply.id, reply.original.as_ref()) {
            Some(crate::timeline::replies::OriginalText::Message { emoji, .. }) => {
                emoji.into_iter().map(|(_, id)| id).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Starts `jobs`: each reads the emoji's image through the SDK's media store and decodes
    /// it off the UI thread, its first frame or its animation, then lands in the store. A first
    /// frame that shows more frames follow asks again, for the animation if it is wanted moving.
    fn run_emoji_jobs(&mut self, jobs: Vec<EmojiJob>) {
        if jobs.is_empty() {
            return;
        }
        let Some(sdk) = self.sdk.clone() else {
            return;
        };
        let (images, scale) = (self.images.clone(), self.scale);
        for job in jobs {
            let updates = sdk.updates();
            let images = images.clone();
            sdk.run(move |client| async move {
                let fetched = match client.session(job.key.account) {
                    Ok(session) => session.media().fetch(job.source.clone()).await.ok(),
                    Err(_) => None,
                };
                let bytes = fetched.map(|data| data.value.bytes);
                match job.fetch {
                    EmojiFetch::Still => {
                        let still = match bytes {
                            Some(bytes) => {
                                tokio::task::spawn_blocking(move || emoji_decode::still(&bytes))
                                    .await
                                    .ok()
                                    .flatten()
                                    .ok_or(EmojiFailure::Decode)
                            }
                            None => Err(EmojiFailure::Fetch),
                        };
                        updates.send(move |shell| {
                            let changed = shell.emoji_images.landed(&job, still);
                            if shell.emoji_images.wants_animation(job.key) {
                                shell.want_emoji();
                            }
                            changed
                        });
                    }
                    EmojiFetch::Moving => {
                        let moving = match (bytes, images) {
                            (Some(bytes), Some(images)) => {
                                emoji_decode::moving(&images, bytes, scale)
                                    .await
                                    .ok_or(EmojiFailure::Decode)
                            }
                            _ => Err(EmojiFailure::Fetch),
                        };
                        updates.send(move |shell| shell.emoji_images.moved(&job, moving));
                    }
                }
            });
        }
    }
}

/// Timeline `open`'s items on screen and [`NEAR_ROWS`] each side, each with whether it is on
/// screen.
fn near_items(open: &OpenTimeline) -> impl Iterator<Item = (&TimelineItem, bool)> {
    let visible = super::received_media::visible_span(open);
    let from = visible.start.saturating_sub(NEAR_ROWS);
    let to = (visible.end + NEAR_ROWS).min(open.items.len());
    open.items
        .iter()
        .enumerate()
        .skip(from)
        .take(to.saturating_sub(from))
        .map(move |(at, item)| (item.as_ref(), visible.contains(&at)))
}

/// The message `item` draws: a received one's id, or an unsent one's.
fn item_id(item: &TimelineItem) -> Option<Uuid> {
    match item {
        TimelineItem::Message { id, .. } | TimelineItem::LocalEcho { id, .. } => Some(*id),
        _ => None,
    }
}

/// The custom emoji row `item` of `open` draws, into `ids`: its text (an edit in flight's own),
/// the original it replies to, and its reaction chips.
fn item_emoji(
    open: &OpenTimeline,
    item: &TimelineItem,
    outgoing: &OutgoingSnapshot,
    ids: &mut BTreeSet<Uuid>,
) {
    match item {
        TimelineItem::Message {
            id,
            message,
            content,
            reply,
            ..
        } => {
            ids.extend(custom_reactions(message, outgoing));
            let shown = open
                .changes
                .get(*id)
                .and_then(|change| change.edit.as_ref())
                .map_or(content, |(_, parsed)| parsed);
            ids.extend(custom_emoji_ids(shown));
            if let Some(papo_sdk_ui::ReplyOriginal::Held { content, .. }) = reply {
                ids.extend(custom_emoji_ids(content));
            }
        }
        TimelineItem::LocalEcho { id, .. } => {
            if let Some(echo) = open.echoes.get(*id) {
                ids.extend(custom_emoji_ids(&echo.content));
            }
        }
        _ => {}
    }
}

/// The custom emoji `message`'s reaction chips draw, read as the chips read them.
fn custom_reactions(message: &papo_sdk::Message, outgoing: &OutgoingSnapshot) -> Vec<Uuid> {
    reaction_chips(message, outgoing)
        .into_iter()
        .filter_map(|chip| match chip.emoji {
            ReactionEmoji::Custom(id) => Some(id),
            ReactionEmoji::Unicode(_) => None,
        })
        .collect()
}
