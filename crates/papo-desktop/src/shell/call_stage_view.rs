//! The shell's side of the call's stage under the header pills (`docs/design.md` §17.2, §17.4):
//! which stage is drawn (the shown call channel's, or the client's call brought here), how tall,
//! its spotlight and layout (`call_arrangement`); the layout dropdowns are `call_layout_menu`'s.
//!
//! The one place that says which stage is drawn: the view, a press on its tiles, its drag edge
//! and the videos received all ask `drawn_stage`.
//!
//! Owns these; the stage's look is `call_stage`'s.

use rune::{El, el};

use super::Shell;
use crate::call_arrangement::{CallLayout, grown_height};
use crate::call_layout::{Room, tile_aspect};
use crate::call_layouts::LayoutSurface;
use crate::call_presentation::Elsewhere;
use crate::call_spotlight::{TileKey, on_stage};
use crate::call_stage::StagePlace;
use crate::call_video::CallVideo;
use crate::design::{
    HEADER_PILL_HEIGHT, HERE_VIDEO_PT, Look, SPACE_MD, STAGE_INSET_PT, TILE_GAP_PT,
    VIDEO_STAGE_MAX_SHARE, VIDEO_STAGE_MIN_PT, video_stage_height, video_stage_height_at,
};
use crate::timeline::TimelineKey;

/// The stage drawn under the header pills: whose channel, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DrawnStage {
    pub(super) key: TimelineKey,
    /// The shown call channel's own (`false`), or the client's call brought here.
    pub(super) here: bool,
}

impl DrawnStage {
    /// Where its dragged height is kept: its channel's, or the one for any call shown here.
    pub(super) fn height_at(self) -> crate::call_stage_heights::StageAt {
        if self.here {
            crate::call_stage_heights::StageAt::Here
        } else {
            crate::call_stage_heights::StageAt::Channel(self.key.channel)
        }
    }
}

impl Shell {
    /// The stage drawn: the shown call channel's; else, with Show the call here, the client's
    /// call's; else none.
    pub(super) fn drawn_stage(&self) -> Option<DrawnStage> {
        if let Some(key) = self.shown_call_channel() {
            return Some(DrawnStage { key, here: false });
        }
        if self.calls.presentation.elsewhere() != Elsewhere::Here {
            return None;
        }
        let active = self.call.active()?;
        Some(DrawnStage {
            key: TimelineKey {
                account: active.account,
                channel: active.channel,
            },
            here: true,
        })
    }

    /// Whether `key` is the client's call's channel.
    pub(super) fn is_client_call(&self, key: TimelineKey) -> bool {
        self.call
            .active()
            .is_some_and(|active| active.account == key.account && active.channel == key.channel)
    }

    /// How `drawn` is drawn beyond what it shows: brought here, shrunk to its strip, or grown
    /// into its room of avatars (only the client's call's own stage shrinks or grows).
    pub(super) fn stage_state(&self, drawn: DrawnStage) -> crate::call_stage::StageState {
        let own = self.is_client_call(drawn.key);
        let presentation = &self.calls.presentation;
        crate::call_stage::StageState {
            here: drawn.here,
            shrunk: own && !drawn.here && presentation.shrunk(),
            voice_grown: own && !drawn.here && presentation.voice_grown(),
        }
    }

    /// The client's call's stage is drawn whole (not shrunk to its strip): its videos show.
    pub(super) fn client_stage_drawn(&self) -> bool {
        self.drawn_stage().is_some_and(|drawn| {
            self.is_client_call(drawn.key) && (drawn.here || !self.calls.presentation.shrunk())
        })
    }

    /// The spotlit tile and the layout for `drawn`: a tile spotlit by hand takes it whatever
    /// the layout; unless the Grid was chosen, the newest share, else the featured picture (the
    /// speaker's), unless Show everyone was the last choice.
    pub(super) fn stage_spotlight(&self, drawn: DrawnStage) -> (Option<TileKey>, CallLayout) {
        let stage = self.call.stage(drawn.key.account, drawn.key.channel);
        let tiles = on_stage(stage.people());
        let spotlight = &self.calls.spotlight;
        let chosen = self.calls.layouts.get(LayoutSurface::Stage);
        if chosen == CallLayout::Grid {
            return (spotlight.by_hand(&tiles), chosen);
        }
        let spotlit = spotlight.spotlit(&tiles);
        // The featured picture (the speaker's, by default) unless everyone was asked for.
        let spotlit = if spotlight.everyone_chosen() {
            spotlit
        } else {
            spotlit.or_else(|| spotlight.featured(&tiles))
        };
        (spotlit, chosen)
    }

    /// The client's call's featured picture (`Spotlight::featured`), if anyone's video is on.
    pub(super) fn featured_tile(&self) -> Option<TileKey> {
        let active = self.call.active()?;
        let stage = self.call.stage(active.account, active.channel);
        self.calls.spotlight.featured(&on_stage(stage.people()))
    }

    /// The stage under the header pills, while one is drawn.
    pub(super) fn stage(&self, look: &Look) -> Option<El> {
        let drawn = self.drawn_stage()?;
        let key = drawn.key;
        let channel = if drawn.here {
            self.call_names(key.account, key.channel).0
        } else {
            self.shown_channel_name().unwrap_or_default()
        };
        let stage = self.call.stage(key.account, key.channel);
        // Brought here before the call is in, there is nothing to show: the pill says it.
        if drawn.here && !matches!(stage, crate::call::shown::Stage::Inside { .. }) {
            return None;
        }
        let (_, layout) = self.stage_spotlight(drawn);
        let own_call = self.is_client_call(key);
        let placement = self
            .calls
            .places
            .stage
            .placed()
            .filter(|_| own_call && self.client_stage_drawn());
        let chat_hidden = !drawn.here && self.call_chat_hidden_here();
        let shown = crate::call_stage::Shown {
            stage: &stage,
            account: key.account,
            channel,
            photos: &self.avatar_photos(),
            widths: self.calls.stage_widths,
            videos: &self.calls.videos,
            video_height_pt: self.stage_height_pt(drawn, chat_hidden, look),
            placement,
            place: if drawn.here {
                StagePlace::Here
            } else {
                StagePlace::Channel
            },
            layout,
            shrunk: own_call && !drawn.here && self.calls.presentation.shrunk(),
            voice_grown: self.stage_state(drawn).voice_grown,
            strip: self.calls.places.strip.placed(),
            voice: self.calls.places.voice.placed(),
            chat_hidden,
        };
        Some(
            el().w_full()
                .px(STAGE_INSET_PT)
                .pt(look.space(SPACE_MD))
                // The rows the conversation scrolls under the stage don't light through it: a
                // hover group occludes only while it takes the pointer itself.
                .on_hover_change_any(|_, _| {})
                .child(crate::call_stage::view(&shown, look)),
        )
    }

    /// How tall `drawn`'s video stage is: the whole conversation with its chat hidden, else
    /// its channel's dragged height, else the default (360 pt brought here), grown by itself
    /// while its tiles would be too small.
    pub(super) fn stage_height_pt(&self, drawn: DrawnStage, chat_hidden: bool, look: &Look) -> f32 {
        let conversation_pt = self.conversation_rect[3];
        if chat_hidden {
            // Under the header's pills (their row and its gap above and below), down to the
            // stage's inset from the bottom.
            let pills = look.space(HEADER_PILL_HEIGHT) + 3.0 * look.space(SPACE_MD);
            return (conversation_pt - pills - STAGE_INSET_PT).max(VIDEO_STAGE_MIN_PT);
        }
        if let Some(share) = self.calls.stage_heights.share(drawn.height_at()) {
            return video_stage_height_at(conversation_pt, share);
        }
        let default_pt = if drawn.here {
            HERE_VIDEO_PT
        } else {
            video_stage_height(conversation_pt)
        };
        self.grown_stage_pt(drawn, default_pt, conversation_pt)
    }

    /// The stage at `default_pt`, grown by itself until its tiles are usable (Christian,
    /// 2026-12-02), at most its largest share of the conversation.
    fn grown_stage_pt(&self, drawn: DrawnStage, default_pt: f32, conversation_pt: f32) -> f32 {
        let Some(width_pt) = self.calls.stage_widths.stage else {
            return default_pt;
        };
        let stage = self.call.stage(drawn.key.account, drawn.key.channel);
        let people = stage.people();
        // It grows for the videos (§17.12), as many as are received; someone talking with the
        // camera off only takes a spare tile, and the rest are avatars in the row: neither
        // grows it, so it never moves between words.
        let tiles = earning(people, crate::call_engine::received_videos());
        // Nobody earns a tile (a voice call's room of avatars): nothing to grow for.
        if tiles.is_empty() {
            return default_pt;
        }
        let aspects: Vec<f32> = tiles
            .iter()
            .map(|&tile| {
                let picture = people
                    .iter()
                    .find(|person| person.user == tile.user)
                    .and_then(|person| self.picture_of(tile, person));
                tile_aspect(picture.and_then(CallVideo::picture_aspect))
            })
            .collect();
        let (spotlit, chosen) = self.stage_spotlight(drawn);
        let spotlit = spotlit.and_then(|tile| tiles.iter().position(|&each| each == tile));
        let surface_of = |room: Room| {
            if drawn.here {
                crate::call_scene::Surface::Here
            } else {
                crate::call_scene::Surface::of_channel(room)
            }
        };
        // Someone without a tile of their own sits in the avatar row: its band and gap are no
        // room for tiles.
        let with_row = people
            .iter()
            .any(|person| !tiles.contains(&TileKey::camera(person.user)));
        let room_of = |height_pt: f32| {
            let room = crate::call_stage::video::tile_room(Some(width_pt), height_pt, drawn.here);
            let band_pt = if with_row {
                surface_of(room).measures().avatar_band_pt + TILE_GAP_PT
            } else {
                0.0
            };
            Room {
                height_pt: (room.height_pt - band_pt).max(0.0),
                ..room
            }
        };
        let largest_pt = (conversation_pt * VIDEO_STAGE_MAX_SHARE).max(default_pt);
        grown_height(
            &aspects,
            spotlit,
            chosen,
            [default_pt, largest_pt],
            room_of,
            surface_of,
        )
    }
}

/// The videos the stage grows for: shares and cameras, others' as far as they are received,
/// yours always.
fn earning(people: &[crate::call::shown::Person], received: usize) -> Vec<TileKey> {
    let mut left = received;
    let mut tiles = Vec::new();
    for tile in on_stage(people) {
        let Some(person) = people.iter().find(|person| person.user == tile.user) else {
            continue;
        };
        let video = match tile.kind {
            papo_sdk::VideoKind::Screen => true,
            papo_sdk::VideoKind::Camera => person.camera,
        };
        if !video {
            continue;
        }
        if !person.you {
            if left == 0 {
                continue;
            }
            left -= 1;
        }
        tiles.push(tile);
    }
    tiles
}
