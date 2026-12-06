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
    HEADER_PILL_HEIGHT, HERE_VIDEO_PT, Look, SPACE_MD, STAGE_INSET_PT, VIDEO_CONTROLS_ROW_PT,
    VIDEO_STAGE_MAX_SHARE, VIDEO_STAGE_MIN_PT, VIDEO_STAGE_PAD_PT, video_stage_height,
    video_stage_height_at,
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
        let (spotlit, layout) = self.stage_spotlight(drawn);
        let own_call = self.is_client_call(key);
        let chat_hidden = !drawn.here && self.call_chat_hidden_here();
        let shown = crate::call_stage::Shown {
            stage: &stage,
            account: key.account,
            channel,
            photos: &self.avatar_photos(),
            widths: self.calls.stage_widths,
            videos: &self.calls.videos,
            video_height_pt: self.stage_height_pt(drawn, chat_hidden, look),
            spotlit,
            place: if drawn.here {
                StagePlace::Here
            } else {
                StagePlace::Channel
            },
            layout,
            shrunk: own_call && !drawn.here && self.calls.presentation.shrunk(),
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
    fn stage_height_pt(&self, drawn: DrawnStage, chat_hidden: bool, look: &Look) -> f32 {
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

    /// The tiles of `people` visibly drawn in `room` with `spotlit` and `chosen` (excluding any
    /// non-spotlit tiles collapsed into a spotlight "+n" overflow badge).
    pub(super) fn visible_arranged_tiles(
        &self,
        people: &[crate::call::shown::Person],
        spotlit: Option<TileKey>,
        chosen: CallLayout,
        room: Room,
    ) -> Vec<TileKey> {
        let tiles = on_stage(people);
        let aspects = self.tile_aspects(people, &tiles);
        let spotlit_index = spotlit.and_then(|tile| tiles.iter().position(|&each| each == tile));
        crate::call_arrangement::visible_tile_indices(&aspects, spotlit_index, chosen, room)
            .into_iter()
            .filter_map(|index| tiles.get(index).copied())
            .collect()
    }

    /// The tiles visibly drawn on the client's active stage (in its channel or brought here).
    pub(super) fn stage_visible_tiles(
        &self,
        people: &[crate::call::shown::Person],
    ) -> Vec<TileKey> {
        let Some(drawn) = self.drawn_stage() else {
            return Vec::new();
        };
        let (spotlit, chosen) = self.stage_spotlight(drawn);
        let under_pt = if drawn.here {
            VIDEO_STAGE_PAD_PT
        } else {
            VIDEO_CONTROLS_ROW_PT
        };
        let room = Room {
            width_pt: self.calls.stage_widths.stage.unwrap_or(0.0) - 2.0 * VIDEO_STAGE_PAD_PT,
            height_pt: self.calls.stage_drawn_pt - VIDEO_STAGE_PAD_PT - under_pt,
        };
        self.visible_arranged_tiles(people, spotlit, chosen, room)
    }

    fn tile_aspects(&self, people: &[crate::call::shown::Person], tiles: &[TileKey]) -> Vec<f32> {
        tiles
            .iter()
            .map(|&tile| {
                let picture = people
                    .iter()
                    .find(|person| person.user == tile.user)
                    .and_then(|person| self.picture_of(tile, person));
                tile_aspect(picture.and_then(CallVideo::picture_aspect))
            })
            .collect()
    }

    /// The stage at `default_pt`, grown by itself until its tiles are usable (Christian,
    /// 2026-12-02), at most its largest share of the conversation.
    fn grown_stage_pt(&self, drawn: DrawnStage, default_pt: f32, conversation_pt: f32) -> f32 {
        let Some(width_pt) = self.calls.stage_widths.stage else {
            return default_pt;
        };
        let stage = self.call.stage(drawn.key.account, drawn.key.channel);
        let people = stage.people();
        let tiles = on_stage(people);
        let aspects = self.tile_aspects(people, &tiles);
        let (spotlit, chosen) = self.stage_spotlight(drawn);
        let spotlit = spotlit.and_then(|tile| tiles.iter().position(|&each| each == tile));
        // Brought here, no controls row; in the channel, the controls' own row.
        let under_pt = if drawn.here {
            VIDEO_STAGE_PAD_PT
        } else {
            VIDEO_CONTROLS_ROW_PT
        };
        let room_of = |height_pt: f32| Room {
            width_pt: width_pt - 2.0 * VIDEO_STAGE_PAD_PT,
            height_pt: height_pt - VIDEO_STAGE_PAD_PT - under_pt,
        };
        let largest_pt = (conversation_pt * VIDEO_STAGE_MAX_SHARE).max(default_pt);
        grown_height(&aspects, spotlit, chosen, [default_pt, largest_pt], room_of)
    }
}
