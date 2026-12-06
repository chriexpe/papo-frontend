//! The previews Settings' pages open with (`docs/design.md` §8: "a page is a title, its scope,
//! an optional preview, and groups of rows"): which page shows which, and drawing them. The
//! Profile page shows the account's own card (`settings_account`); the Appearance pages show the
//! showroom's landing scene (`crate::showroom`) framed as the app (`sample_frame`), at the look
//! being chosen, a drag's included.
//!
//! On Appearance's sub-pages the preview stays above the rows, so a change shows while its
//! control is in use; elsewhere it leads the page and scrolls with it. A short window keeps the
//! controls first: a preview stays above the rows only while they keep room of their own, else
//! it scrolls with them, and where even that would fill the view the page shows none.

use rune::El;

use super::Shell;
use super::samples::SampleRows;
use crate::design::Look;
use crate::settings::PageId;
use crate::settings::view::PagePreview;
use crate::showroom::{self, picks};
use crate::timeline::Style;
use crate::timeline::sample::{Pick, rows};

/// A page's preview frame height, in points: the page's own share of the panel, which still
/// leaves its controls in view. Larger text scrolls inside the frame rather than growing it.
const PAGE_FRAME_PT: f32 = 300.0;
/// The frame kept above a sub-page's rows: smaller, so the control under it stays in view.
const PINNED_FRAME_PT: f32 = 220.0;
/// Conversations' frame: taller, as it holds media at the sizes being chosen (larger ones scroll
/// inside it).
const MEDIA_FRAME_PT: f32 = 380.0;

/// What a pinned preview leaves the rows under it at least, in points: a few rows in view, so
/// the control being used stays reachable and visible as it changes the preview. Less room, and
/// the preview scrolls with the rows instead.
const PINNED_LEAVES_PT: f32 = 200.0;
/// What a preview leading the rows leaves under it at least when the page opens, in points:
/// the first row. Less room, and the page shows no preview (its controls are what matter).
const LEADING_LEAVES_PT: f32 = 80.0;

/// Page `page`'s sample preview: its frame's height in points and whether it is meant to stay
/// above the rows; none for a page without sample rows.
fn sample_frame_of(page: PageId) -> Option<(f32, bool)> {
    match page {
        PageId::Appearance => Some((PAGE_FRAME_PT, false)),
        PageId::Background | PageId::Shape | PageId::Highlights => Some((PINNED_FRAME_PT, true)),
        PageId::Conversations => Some((MEDIA_FRAME_PT, false)),
        _ => None,
    }
}

/// Where a preview `height_pt` tall, meant to stay above the rows when `pinned`, goes in `room_pt`
/// under the page's head (none before the page was measured: where it is meant to): `Some(true)`
/// above the rows, `Some(false)` scrolling with them, none when it would leave them no room.
fn placed(height_pt: f32, pinned: bool, room_pt: Option<f32>) -> Option<bool> {
    let Some(room_pt) = room_pt else {
        return Some(pinned);
    };
    if pinned && room_pt >= height_pt + PINNED_LEAVES_PT {
        return Some(true);
    }
    (room_pt >= height_pt + LEADING_LEAVES_PT).then_some(false)
}

/// `#RRGGBB` as 8-bit sRGB; none for anything else.
fn rgb_of(colour: &str) -> Option<[u8; 3]> {
    let hex = colour.strip_prefix('#').filter(|hex| hex.len() == 6)?;
    let channel = |at: usize| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}

/// The sample rows page `page` previews; none for a page without sample rows.
pub(super) fn sample_rows(page: PageId) -> Vec<SampleRows> {
    match page {
        PageId::Appearance | PageId::Background | PageId::Shape => vec![SampleRows {
            channel: showroom::GENERAL,
            pick: Pick::Only(&picks::LANDING),
        }],
        // Times, avatars and grouping on a short exchange; then each kind of media the Media
        // rows size, play or hide.
        PageId::Conversations => vec![
            SampleRows {
                channel: showroom::GENERAL,
                pick: Pick::Only(&picks::CONVERSATION_TEXT),
            },
            SampleRows {
                channel: showroom::ARCHIVE,
                pick: Pick::Only(&picks::CONVERSATION_MEDIA),
            },
            SampleRows {
                channel: showroom::DEVELOPMENT,
                pick: Pick::Only(&picks::CONVERSATION_CARD),
            },
        ],
        // Every highlight the hues colour, beside ordinary rows.
        PageId::Highlights => vec![SampleRows {
            channel: showroom::GENERAL,
            pick: Pick::Only(&picks::HIGHLIGHTS),
        }],
        _ => Vec::new(),
    }
}

impl Shell {
    /// Where page `page`'s sample preview goes in the room the page has: above the rows
    /// (`true`), scrolling with them (`false`), or nowhere (none, also for a page without one).
    /// What shows and what holds media (`shown_samples`) both follow it.
    pub(super) fn sample_placement(&self, page: PageId) -> Option<bool> {
        let (height_pt, pinned) = sample_frame_of(page)?;
        placed(height_pt, pinned, self.settings_room_pt)
    }

    /// The room under the Settings page's head is `height_pt` tall. Returns whether that moved a
    /// preview (above the rows, with them, or away), which asks for its media again.
    pub(crate) fn settings_room_measured(&mut self, height_pt: f32) -> bool {
        let page = self
            .settings
            .as_ref()
            .map(crate::settings::SettingsPanel::page);
        let before = page.map(|page| self.sample_placement(page));
        self.settings_room_pt = Some(height_pt);
        let after = page.map(|page| self.sample_placement(page));
        if before == after {
            return false;
        }
        self.poll_samples();
        true
    }

    /// The preview page `page` opens with, at `look`; none for a page without one.
    pub(crate) fn page_preview(
        &self,
        page: PageId,
        look: &Look,
        reduced_motion: bool,
    ) -> Option<PagePreview> {
        match page {
            PageId::Profile => {
                let facts = self.account_facts()?;
                Some(PagePreview {
                    el: self.profile_preview(&facts, look),
                    pinned: false,
                })
            }
            PageId::Appearance
            | PageId::Background
            | PageId::Shape
            | PageId::Highlights
            | PageId::Conversations => {
                let pinned = self.sample_placement(page)?;
                let (height_pt, _) = sample_frame_of(page)?;
                Some(PagePreview {
                    el: self.sample_preview(page, height_pt, look, reduced_motion)?,
                    pinned,
                })
            }
            PageId::Notifications => Some(PagePreview {
                el: self.notification_example(look)?,
                pinned: false,
            }),
            PageId::ServerOverview => Some(PagePreview {
                el: self.server_card_preview(look)?,
                pinned: false,
            }),
            PageId::ServerRole(role) | PageId::ServerRoleColour(role) => Some(PagePreview {
                el: self.role_colour_example(role, look)?,
                pinned: page == PageId::ServerRoleColour(role),
            }),
            _ => None,
        }
    }

    /// Notifications' example (§8, D9 additions): what a notification of a sample mention says,
    /// worded by the notifier's own rules from the SDK's snippet, its body hidden while "Show the
    /// message" is off. An example inside the panel, never posted: the system draws the real one.
    fn notification_example(&self, look: &Look) -> Option<El> {
        let showroom = self.showroom.as_ref()?;
        let shown = self
            .account_facts()
            .and_then(|facts| facts.notifications)
            .is_none_or(|switches| switches.message_preview);
        let (channel, index) = showroom.find(picks::MENTION_YOU)?;
        let papo_sdk_ui::TimelineItem::Message {
            message, content, ..
        } = channel.timeline.items.get(index)?.as_ref()
        else {
            return None;
        };
        let snippet = papo_sdk_ui::snippet(message, content);
        let place = papo_sdk_ui::NotificationPlace::Channel(Some(channel.name.to_owned()));
        let facts = crate::notifier::text::Facts {
            sender: showroom::name_of(showroom::NANDO).map(|(name, _)| name),
            place: &place,
            server: Some(crate::strings::showroom_server()),
            body: shown.then_some(&snippet),
        };
        let words = crate::notifier::text::words(&facts, &showroom.resources, false);
        Some(crate::sample_frame::notification(
            &words.title,
            &words.body,
            self.showroom_icon.as_ref(),
            look,
        ))
    }

    /// Server settings › Overview's preview (§8: "the server's card on the server Overview"):
    /// the card of the server the panel sets up, as its pill grows it, read-only.
    fn server_card_preview(&self, look: &Look) -> Option<El> {
        let account = self.settings.as_ref()?.scope().server_account()?;
        let server = self.nav.servers().get(account.server())?;
        let facts = if self
            .nav
            .selected()
            .is_some_and(|shown| shown.id == server.id)
        {
            self.card_facts()
        } else {
            crate::server_card::CardFacts::default()
        };
        Some(crate::channel_pane::card_preview(
            server,
            self.icons.get(&server.id),
            &facts,
            look,
        ))
    }

    /// A role's page and its Colour page: the role's chip and a name in its colour, as messages
    /// and cards draw them (fitted to the floors), so a colour's effect reads before it is kept.
    /// While this role's dot is dragged (its colour draft), the draft's colour, as it would be
    /// saved; the saved colour again once the draft is dropped or answered.
    fn role_colour_example(&self, role: papo_sdk::Uuid, look: &Look) -> Option<El> {
        let facts = self.server_facts()?;
        let role = facts.role(role)?;
        let drafted = facts
            .colour_draft
            .filter(|(drafted, _)| *drafted == role.id)
            .map(|(_, colour)| crate::settings::role_colour::hex_of(colour));
        let colour = drafted.or_else(|| role.colour.clone());
        let rgb = colour.as_deref().and_then(rgb_of);
        Some(crate::sample_frame::role_example(&role.name, rgb, look))
    }

    /// Page `page`'s sample rows framed as the app, `height_pt` tall.
    fn sample_preview(
        &self,
        page: PageId,
        height_pt: f32,
        look: &Look,
        reduced_motion: bool,
    ) -> Option<El> {
        let style = self.sample_style(look, reduced_motion);
        let groups = sample_rows(page);
        let first = groups.first()?;
        let channel = self.showroom.as_ref()?.channel(first.channel)?.name;
        let rows = rune::col()
            .w_full()
            .children(groups.iter().filter_map(|group| {
                let open = self.sample_timeline(group.channel)?;
                Some(rows::<Shell>(open, group.pick, &style))
            }));
        Some(crate::sample_frame::framed(
            crate::sample_frame::Sample {
                channel,
                rows,
                height_pt,
            },
            look,
        ))
    }

    /// How sample rows look: the conversation's style at the look and settings shown, with
    /// media that play in place but take no press, and nothing pointed at or being written.
    pub(super) fn sample_style(&self, look: &Look, reduced_motion: bool) -> Style {
        let mut media = self.media_style(look, reduced_motion);
        media.interactive = false;
        media.surface = crate::message_media::received::MediaSurface::Preview;
        media.favorite_gifs = std::sync::Arc::default();
        Style {
            layout: self.message_layout(),
            look: *look,
            time: self.local_time.clone(),
            today: self.today,
            hourglass: false,
            selected: None,
            reacting: self.reacting(),
            insets_pt: [0.0, 0.0],
            unsent: self.unsent.clone(),
            media,
            saved_pill: None,
            emoji: self.emoji_looks(),
            pointed: [None, None],
            avatars: self.avatar_photos(),
        }
    }
}
