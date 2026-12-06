//! The previews Settings' pages open with (`docs/design.md` §8: "a page is a title, its scope,
//! an optional preview, and groups of rows"): which page shows which, and drawing them. The
//! Profile page shows the account's own card (`settings_account`); the Appearance pages show the
//! showroom's landing scene (`crate::showroom`) framed as the app (`sample_frame`), at the look
//! being chosen, a drag's included.
//!
//! On Appearance's sub-pages the preview stays above the rows, so a change shows while its
//! control is in use; elsewhere it leads the page and scrolls with it.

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
            PageId::Appearance => Some(PagePreview {
                el: self.sample_preview(page, PAGE_FRAME_PT, look, reduced_motion)?,
                pinned: false,
            }),
            PageId::Background | PageId::Shape | PageId::Highlights => Some(PagePreview {
                el: self.sample_preview(page, PINNED_FRAME_PT, look, reduced_motion)?,
                pinned: true,
            }),
            PageId::Conversations => Some(PagePreview {
                el: self.sample_preview(page, MEDIA_FRAME_PT, look, reduced_motion)?,
                pinned: false,
            }),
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
    fn role_colour_example(&self, role: papo_sdk::Uuid, look: &Look) -> Option<El> {
        let facts = self.server_facts()?;
        let role = facts.role(role)?;
        let rgb = role.colour.as_deref().and_then(rgb_of);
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
