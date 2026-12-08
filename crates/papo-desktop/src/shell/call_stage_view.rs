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
use crate::call::shown::Person;
use crate::call_arrangement::CallLayout;
use crate::call_growth::{Planned, grown_height};
use crate::call_layout::NO_PICTURE_ASPECT;
use crate::call_layout::Room;
use crate::call_places::{VideoShape, counts, videos_of, wanted, with_spotlit, without_too_wide};
use crate::call_presentation::Elsewhere;
use crate::call_scene::{Surface, reading};
use crate::call_spotlight::{TileKey, on_stage};
use crate::call_stage::StagePlace;
use crate::design::{
    HEADER_PILL_HEIGHT, HERE_VIDEO_PT, Look, SPACE_MD, STAGE_INSET_PT, VIDEO_STAGE_MAX_SHARE,
    VIDEO_STAGE_MIN_PT, video_stage_height, video_stage_height_at,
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
        let (chosen, pinned, featured) = self.stage_pictures(stage.people());
        let spotlit = if chosen == CallLayout::Grid {
            pinned
        } else {
            pinned.or(featured)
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
        let layout = self
            .calls
            .layouts
            .get(crate::call_layouts::LayoutSurface::Stage);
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
            video_height_pt: self.stage_height_pt(drawn, stage.people(), chat_hidden, look),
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
    pub(super) fn stage_height_pt(
        &self,
        drawn: DrawnStage,
        people: &[Person],
        chat_hidden: bool,
        look: &Look,
    ) -> f32 {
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
        self.grown_stage_pt(drawn, people, default_pt, conversation_pt)
    }

    /// The stage at `default_pt`, grown by itself until its videos have usable tiles
    /// (`call_growth`), at most its largest share of the conversation.
    fn grown_stage_pt(
        &self,
        drawn: DrawnStage,
        people: &[Person],
        default_pt: f32,
        conversation_pt: f32,
    ) -> f32 {
        let Some(width_pt) = self.calls.stage_widths.stage else {
            return default_pt;
        };
        let (counts, _) = counts(people, crate::call_engine::received_videos(), None);
        // No video (a voice call's room of avatars): nothing to grow for.
        if counts.earners == 0 {
            return default_pt;
        }
        let (chosen, pinned, featured) = self.stage_pictures(people);
        let videos = &self.calls.videos;
        let shape_of = |tile: TileKey| {
            people
                .iter()
                .find(|person| person.user == tile.user)
                .map_or(NO_PICTURE_ASPECT, |person| videos.tile_shape(tile, person))
        };
        let shown: Vec<_> = videos_of(people)
            .into_iter()
            .map(|(tile, person)| {
                (
                    tile,
                    VideoShape {
                        shape: videos.tile_shape(tile, person),
                        yours: person.you,
                    },
                )
            })
            .collect();
        let picture = pinned.or(featured);
        let picture_shape = picture.map(shape_of);
        let input = Growth {
            here: drawn.here,
            width_pt,
            default_pt,
            largest_pt: (conversation_pt * VIDEO_STAGE_MAX_SHARE).max(default_pt),
            counts,
            chosen,
            pinned,
            featured,
            shown,
            picture_counts: with_spotlit(counts, picture, people, None),
            remote_picture: picture.is_some_and(|tile| crate::call_places::received(tile, people)),
            picture_shape,
            received: crate::call_engine::received_videos(),
        };
        let mut last = self.calls.growth.borrow_mut();
        if let Some((previous, height_pt)) = last.as_ref()
            && previous == &input
        {
            return *height_pt;
        }
        let height_pt = input.height_pt();
        *last = Some((input, height_pt));
        height_pt
    }
}

/// Complete inputs to automatic growth. Drawing and placement can ask for the
/// same geometry in one frame. Talker deadlines belong to placement and never
/// participate in this cache.
#[derive(PartialEq)]
pub(super) struct Growth {
    here: bool,
    width_pt: f32,
    default_pt: f32,
    largest_pt: f32,
    counts: crate::call_scene::Counts,
    chosen: CallLayout,
    pinned: Option<TileKey>,
    featured: Option<TileKey>,
    shown: Vec<(TileKey, VideoShape)>,
    picture_counts: crate::call_scene::Counts,
    remote_picture: bool,
    picture_shape: Option<f32>,
    received: usize,
}

impl Growth {
    fn height_pt(&self) -> f32 {
        let picture = self.pinned.or(self.featured);
        let all: Vec<_> = self.shown.iter().map(|(_, shape)| *shape).collect();
        let besides: Vec<_> = self
            .shown
            .iter()
            .filter(|(tile, _)| Some(*tile) != picture)
            .map(|(_, shape)| *shape)
            .collect();
        let surface_of = |room: Room| {
            if self.here {
                Surface::Here
            } else {
                Surface::of_channel(room)
            }
        };
        let room_of = |height_pt: f32| {
            crate::call_stage::video::tile_room(Some(self.width_pt), height_pt, self.here)
        };
        let planned = |room: Room| {
            let surface = surface_of(room);
            let (wanted, spotlit) = wanted(self.chosen, self.pinned, self.featured, || {
                reading(surface, room, self.counts)
            });
            // A picture pinned by hand that is no video still takes a tile (as placed); the
            // featured one is always a video, so talking never moves the height.
            let (counts, others, received_left, spotlit_shape) = if spotlit.is_some() {
                (
                    self.picture_counts,
                    &besides,
                    self.received
                        .saturating_sub(usize::from(self.remote_picture)),
                    self.picture_shape,
                )
            } else {
                (self.counts, &all, self.received, None)
            };
            let (plan, counts, holds) =
                without_too_wide(surface, room, wanted, counts, others, received_left);
            // What would take a place: those that fit the band, yours all, others' as far as
            // they are received.
            let mut others_left = received_left;
            let videos = others
                .iter()
                .zip(holds)
                .filter(|(_, holds)| *holds)
                .filter(|(video, _)| {
                    video.yours || {
                        let counted = others_left > 0;
                        others_left = others_left.saturating_sub(1);
                        counted
                    }
                })
                .map(|(video, _)| video.shape)
                .collect();
            Planned {
                surface,
                plan,
                counts,
                spotlit: spotlit_shape,
                videos,
            }
        };
        grown_height([self.default_pt, self.largest_pt], room_of, planned)
    }
}
