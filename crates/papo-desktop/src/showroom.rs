//! The showroom (`docs/design.md` §7, the first-run Appearance step; §8, the previews in
//! Settings): one sample Papo server, as if Papo had been developed inside it. Its people, four
//! channels of messages and their media (real artifacts of the project, bundled) are drawn by
//! the conversation's own renderer, so every example shows exactly what the app does.
//!
//! It is built once per language ([`Showroom::build`]), never per frame, and is never an
//! account's: its account is [`account`], at an address that cannot resolve and that no session
//! has. The SDK paths have nothing for it, every report a sample row sends names a timeline the
//! shell does not hold, and its media's bytes come from [`assets`] alone (`bytes_of`).
//!
//! Owns the sample data and where its media comes from; what each surface shows of it, and how,
//! is the surface's own.

mod archive;
mod assets;
mod cast;
mod conversation;
mod development;
mod general;
mod testing;
mod wire;

use std::sync::{Arc, LazyLock};

use papo_sdk::{AccountId, ResourceSnapshot, ServerAddress, Uuid};

pub(crate) use self::assets::bytes_of;
pub(crate) use self::cast::{
    ARCHIVE, BIA, CECILIA, DANI, DEVELOPMENT, GENERAL, NANDO, PEOPLE, SOUND_CHECK, TESTING, name_of,
};
use crate::timeline::local_time::LocalTime;
use crate::timeline::{OpenTimeline, TimelineKey};

/// The sample server's icon: Papo's own (`assets/icon.png`, 256 px).
pub(crate) const SERVER_ICON: &[u8] = include_bytes!("../assets/showroom/server-icon.png");

/// The showroom's address: `.invalid` never resolves (RFC 2606), so nothing can reach it.
pub(crate) const ADDRESS: &str = "https://showroom.papo.invalid";

static ACCOUNT: LazyLock<AccountId> = LazyLock::new(|| {
    #[expect(
        clippy::expect_used,
        reason = "a constant address the tests parse; it cannot fail at run time"
    )]
    let server = ServerAddress::parse(ADDRESS).expect("the showroom's address parses");
    AccountId::new(server.id(), DANI)
});

/// The showroom's account: Dani on the sample server. No session has it.
pub(crate) fn account() -> AccountId {
    *ACCOUNT
}

/// Whether `account` is the showroom's.
pub(crate) fn is_sample(account: AccountId) -> bool {
    account == *ACCOUNT
}

/// Named sample messages the previews pick from.
pub(crate) mod picks {
    use papo_sdk::Uuid;

    /// The landing scene of `#general`: what every Appearance preview shows.
    pub(crate) const LANDING: [Uuid; 8] = super::general::LANDING;
    /// `@everyone` in `#general`.
    pub(crate) const EVERYONE: Uuid = super::general::G06;
    /// A mention of someone else.
    pub(crate) const MENTION_OTHER: Uuid = super::general::G12;
    /// Dani's own message.
    pub(crate) const OWN: Uuid = super::general::G15;
    /// A reply to Dani.
    pub(crate) const REPLY_TO_YOU: Uuid = super::general::G16;
    /// A mention of Dani.
    pub(crate) const MENTION_YOU: Uuid = super::general::G17;
    /// A message with reactions.
    pub(crate) const REACTIONS: Uuid = super::general::G18;
    /// A landscape picture.
    pub(crate) const LANDSCAPE: Uuid = super::archive::LANDSCAPE;
    /// A GIF.
    pub(crate) const ANIMATION: Uuid = super::archive::ANIMATION;
    /// A short muted video.
    pub(crate) const VIDEO: Uuid = super::archive::VIDEO;
    /// A link card with a picture.
    pub(crate) const PICTURE_CARD: Uuid = super::development::PICTURE_CARD;

    /// Conversations' short exchange: two same-author rows, then another author.
    pub(crate) const CONVERSATION_TEXT: [Uuid; 3] = [
        super::general::G11,
        super::general::G12,
        super::general::G13,
    ];
    /// Conversations' media: a landscape picture, a GIF and a short muted clip.
    pub(crate) const CONVERSATION_MEDIA: [Uuid; 3] = [LANDSCAPE, ANIMATION, VIDEO];
    /// Conversations' link card with a picture.
    pub(crate) const CONVERSATION_CARD: [Uuid; 1] = [PICTURE_CARD];
    /// Message highlights' rows: `@everyone`, a mention of someone else, your own message, a
    /// reply to you, a mention of you and an ordinary follow-up.
    pub(crate) const HIGHLIGHTS: [Uuid; 6] = [
        EVERYONE,
        MENTION_OTHER,
        OWN,
        REPLY_TO_YOU,
        MENTION_YOU,
        REACTIONS,
    ];
}

/// One sample channel: its name and its messages as an open timeline with no SDK window.
pub(crate) struct SampleChannel {
    pub(crate) id: Uuid,
    pub(crate) name: &'static str,
    pub(crate) timeline: OpenTimeline,
}

/// The showroom in one language.
pub(crate) struct Showroom {
    /// The language it was built in (`strings::locale_index`): a change of language builds it
    /// again.
    pub(crate) locale: usize,
    /// The local day its messages are dated from: a new day builds it again.
    pub(crate) day: i64,
    pub(crate) resources: Arc<ResourceSnapshot>,
    pub(crate) channels: Vec<SampleChannel>,
}

impl Showroom {
    /// The showroom in the current language, its messages dated today in `time`.
    pub(crate) fn build(time: &LocalTime) -> Showroom {
        let resources = cast::snapshot();
        let account = account();
        let channels = cast::text_channels()
            .into_iter()
            .map(|(id, name)| {
                let lines: &[conversation::Line] = match id {
                    GENERAL => &general::LINES,
                    ARCHIVE => &archive::LINES,
                    DEVELOPMENT => &development::LINES,
                    TESTING => &testing::LINES,
                    _ => &[],
                };
                let key = TimelineKey {
                    account,
                    channel: id,
                };
                let items = conversation::items(lines, id, time);
                SampleChannel {
                    id,
                    name,
                    timeline: OpenTimeline::sample(key, items, Arc::clone(&resources)),
                }
            })
            .collect();
        Showroom {
            locale: crate::strings::locale_index(),
            day: time.today(),
            resources,
            channels,
        }
    }

    /// Channel `id`.
    pub(crate) fn channel(&self, id: Uuid) -> Option<&SampleChannel> {
        self.channels.iter().find(|channel| channel.id == id)
    }

    /// The channel holding message `id`, and the message's place in its items.
    pub(crate) fn find(&self, id: Uuid) -> Option<(&SampleChannel, usize)> {
        self.channels.iter().find_map(|channel| {
            channel
                .timeline
                .items
                .iter()
                .position(|item| matches!(item.as_ref(), papo_sdk_ui::TimelineItem::Message { id: current, .. } if *current == id))
                .map(|index| (channel, index))
        })
    }
}

#[cfg(test)]
mod tests;
