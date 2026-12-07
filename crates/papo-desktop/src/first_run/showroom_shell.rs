//! The showroom as the first-run step shows it (`docs/design.md` §7: "the full shell of §3,
//! painted with the chosen tokens"), less the rail (one sample server needs none, and the
//! conversation gets its room): the channel pane and the conversation, each drawn by the app's
//! own pieces for the sample server (`crate::showroom`). Its channels switch; the
//! rest is an example, inert, and nothing of it reaches an account.

use std::collections::BTreeMap;

use papo_sdk::Uuid;
use rune::{El, Image, ScrollSpec, Transition, col, el, row};

use crate::design::{
    COMPOSER_HEIGHT, HEADER_PILL_HEIGHT, Look, PANE_EDGE_PT, SPACE_LG, TIMELINE_INSET,
};
use crate::server_list::{AccountEntry, ChannelEntry, ServerEntry};
use crate::shell::Shell;
use crate::showroom::{self, Showroom};
use crate::strings;
use crate::timeline::Style;
use crate::timeline::sample::{Pick, rows};

/// The sample server as the channel pane takes a server: its channels in order (the
/// sound-check room last) and Dani's account.
pub(crate) fn server_entry(showroom: &Showroom) -> ServerEntry {
    let account = showroom::account();
    let mut channels: Vec<ChannelEntry> = showroom
        .channels
        .iter()
        .map(|channel| ChannelEntry {
            id: channel.id.to_string(),
            name: channel.name.to_owned(),
            topic: None,
            badge: crate::badges::Badge::default(),
            notify: None,
            call: false,
        })
        .collect();
    channels.push(ChannelEntry {
        id: showroom::SOUND_CHECK.to_string(),
        name: strings::showroom_channel_sound_check().to_owned(),
        topic: None,
        badge: crate::badges::Badge::default(),
        notify: None,
        call: true,
    });
    let (name, username) = showroom::name_of(showroom::DANI).unwrap_or_default();
    let dani = AccountEntry {
        id: account,
        name: name.to_owned(),
        username: username.to_owned(),
    };
    ServerEntry {
        capabilities: None,
        id: account.server(),
        name: strings::showroom_server().to_owned(),
        address: String::new(),
        url: String::new(),
        host: None,
        owner: showroom::name_of(showroom::CECILIA).map(|(_, username)| username.to_owned()),
        people: u64::try_from(showroom::PEOPLE).ok(),
        icon: None,
        account: Some(dani.clone()),
        accounts: vec![dani],
        channels,
        direct_badges: BTreeMap::new(),
        blocked: Vec::new(),
        own: None,
        badge: crate::badges::Badge::default(),
    }
}

/// The showroom on `channel` (its server as the channel pane takes it: `server`, built with the
/// showroom), its rows drawn with `style`, its server's icon `icon`; with its channel pane when
/// `full`, else its conversation alone.
pub(crate) fn view(
    showroom: &Showroom,
    server: &ServerEntry,
    channel: Uuid,
    icon: Option<&Image>,
    full: bool,
    style: &Style,
    look: &Look,
) -> El {
    let selected = channel.to_string();
    let edge = || el().w(PANE_EDGE_PT).h_full().fill(look.palette.line_subtle);
    let frame = row()
        .key("showroom")
        .w_full()
        .h_full()
        .role("group")
        .label(strings::showroom_example_label())
        .fill(look.palette.surface_content);
    let frame = if full {
        frame
            .child(crate::channel_pane::sample(server, icon, &selected, look))
            .child(edge())
    } else {
        frame
    };
    frame.child(conversation(showroom, channel, style, look))
}

/// The sample channel's conversation: its rows from the first, starting at the newest, under
/// the title pill and over the composer, which are examples.
fn conversation(showroom: &Showroom, channel: Uuid, style: &Style, look: &Look) -> El {
    let Some(sample) = showroom.channel(channel) else {
        return el().grow(1.0);
    };
    let header_pt = look.space(SPACE_LG) + look.space(HEADER_PILL_HEIGHT);
    let foot_pt = look.space(SPACE_LG) * 2.0 + look.space(COMPOSER_HEIGHT);
    let viewport = col()
        // Each channel its own viewport, so a switch starts at its newest row.
        .key(format!("showroom-rows-{channel}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: true })
        .label(sample.name)
        .on_layout_tx(|shell: &mut Shell, rect, tx| {
            if !shell.sample_viewport_moved(rect[1], rect[3]) {
                tx.live_only();
            }
        })
        .child(
            col()
                .w_full()
                .px(look.space(TIMELINE_INSET))
                .pt(header_pt)
                .pb(foot_pt + look.space(TIMELINE_INSET))
                .inert()
                .child(rows::<Shell>(&sample.timeline, Pick::All, style)),
        );
    let header = row()
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .pt(look.space(SPACE_LG))
        .px(look.space(SPACE_LG))
        .transition(Transition::identity())
        .inert()
        .child(crate::sample_frame::title_pill(sample.name, look));
    let foot = el()
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .padding(look.space(SPACE_LG))
        .transition(Transition::identity())
        .inert()
        .child(crate::sample_frame::composer_pill(sample.name, look));
    col()
        .key("showroom-conversation")
        .role("main")
        .label(sample.name)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(look.palette.surface_content)
        .child(viewport)
        .child(header)
        .child(foot)
}
