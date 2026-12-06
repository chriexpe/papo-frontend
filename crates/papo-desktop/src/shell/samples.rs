//! The shell's side of the showroom (`crate::showroom`): building it in the language in effect,
//! and which of its rows the window shows now (a Settings page's preview, the first-run
//! showroom), so their media are wanted while they show and let go once they don't.
//!
//! What a preview draws is `previews`'; the sample data is the showroom's.

use std::sync::Arc;

use papo_sdk::Uuid;
use papo_sdk_ui::TimelineItem;

use super::Shell;
use crate::showroom::Showroom;
use crate::timeline::OpenTimeline;
use crate::timeline::sample::Pick;

/// Rows of one sample channel a surface shows.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct SampleRows {
    pub(crate) channel: Uuid,
    pub(crate) pick: Pick<'static>,
}

impl Shell {
    /// Builds the showroom when a surface that can show it is open (Settings, the first run)
    /// and it was never built, or was built in another language or on another day: its rows and
    /// names follow at once, and its media are asked for again. A launch that never opens one
    /// never builds it.
    pub(super) fn refresh_showroom(&mut self) {
        let wanted = self.settings.is_some()
            || matches!(
                self.first_run_step(),
                crate::first_run::Step::Appearance { .. }
            );
        let current = crate::strings::locale_index();
        let today = self.local_time.today();
        let fresh = self
            .showroom
            .as_ref()
            .is_some_and(|showroom| showroom.locale == current && showroom.day == today);
        if fresh || (!wanted && self.showroom.is_none()) {
            return;
        }
        let showroom = Showroom::build(&self.local_time);
        self.showroom_entry = Some(crate::first_run::showroom_shell::server_entry(&showroom));
        self.showroom = Some(showroom);
        self.want_media();
    }

    /// The sample timeline of channel `channel`.
    pub(crate) fn sample_timeline(&self, channel: Uuid) -> Option<&OpenTimeline> {
        self.showroom
            .as_ref()?
            .channel(channel)
            .map(|channel| &channel.timeline)
    }

    /// The sample rows the window shows now: the first run's showroom, else the open Settings
    /// page's preview while no search covers it. None while no surface shows samples.
    pub(super) fn shown_samples(&self) -> Vec<SampleRows> {
        // The first run's showroom, which owns the panel beside it while it shows.
        // The first run's showroom, while the window has room for it.
        if let crate::first_run::Step::Appearance { channel } = self.first_run_step() {
            if self.first_run_room() == crate::first_run::Room::None {
                return Vec::new();
            }
            return vec![SampleRows {
                channel,
                pick: Pick::All,
            }];
        }
        let Some(panel) = self.settings.as_ref() else {
            return Vec::new();
        };
        if !panel.query().is_empty() {
            return Vec::new();
        }
        // A page too short for its preview shows none.
        if self.sample_placement(panel.page()).is_none() {
            return Vec::new();
        }
        super::previews::sample_rows(panel.page())
    }

    /// The sample messages the window shows, with whether only their still shows (never: a
    /// sample plays where it shows).
    pub(super) fn shown_sample_messages(&self) -> Vec<(Arc<papo_sdk::Message>, bool)> {
        let mut shown = Vec::new();
        for rows in self.shown_samples() {
            let Some(open) = self.sample_timeline(rows.channel) else {
                continue;
            };
            for item in &open.items {
                let TimelineItem::Message { id, message, .. } = item.as_ref() else {
                    continue;
                };
                let picked = match rows.pick {
                    Pick::All => true,
                    Pick::Only(ids) => ids.contains(id),
                };
                if picked {
                    shown.push((Arc::clone(message), false));
                }
            }
        }
        shown
    }

    /// The sample rows' viewport is at `top_pt` and `height_pt` tall (window points): its GIFs
    /// and videos play by how much of them shows there. Returns whether the view changed.
    pub(crate) fn sample_viewport_moved(&mut self, top_pt: f32, height_pt: f32) -> bool {
        // A report from a layout drawn before the samples stopped showing (the window narrowed,
        // the page changed) is no longer theirs.
        if self.shown_samples().is_empty() {
            return false;
        }
        let span = Some((top_pt, top_pt + height_pt));
        if self.sample_span == span {
            return false;
        }
        self.sample_span = span;
        let gifs = self.show_gifs();
        let videos = self.show_videos();
        gifs || videos
    }

    /// The Settings page's scrolling body is at `top_pt` and `height_pt` tall (window points):
    /// a preview scrolled out of it shows none of its samples. Returns whether the view changed.
    pub(crate) fn sample_clip_moved(&mut self, top_pt: f32, height_pt: f32) -> bool {
        let clip = Some((top_pt, top_pt + height_pt));
        if self.sample_clip == clip {
            return false;
        }
        self.sample_clip = clip;
        let gifs = self.show_gifs();
        let videos = self.show_videos();
        gifs || videos
    }

    /// The part of the sample rows' viewport that shows, in window points: inside a Settings
    /// page, only what its body shows of it; on the first run, the viewport. None while no
    /// sample shows.
    pub(super) fn shown_sample_span(&self) -> Option<(f32, f32)> {
        let (top_pt, bottom_pt) = self.sample_span?;
        let first_run = matches!(
            self.first_run_step(),
            crate::first_run::Step::Appearance { .. }
        );
        let Some((clip_top_pt, clip_bottom_pt)) = self.sample_clip.filter(|_| !first_run) else {
            return Some((top_pt, bottom_pt));
        };
        let top_pt = top_pt.max(clip_top_pt);
        let bottom_pt = bottom_pt.min(clip_bottom_pt).max(top_pt);
        Some((top_pt, bottom_pt))
    }

    /// The window's poll: when what shows of the samples changed since the last look (a page, the
    /// search typed into, a surface opened or closed), their media are wanted again, and with
    /// none shown their viewport is forgotten, so nothing of theirs keeps playing or held.
    /// Returns whether the view changed.
    pub(super) fn poll_samples(&mut self) -> bool {
        let shown = self.shown_samples();
        // A viewport that reported once (a frame drawn before the window was measured, say) is
        // forgotten too, so nothing of it is left playing.
        let stale = shown.is_empty() && (self.sample_span.is_some() || self.sample_clip.is_some());
        if shown == self.samples_shown && !stale {
            return false;
        }
        if shown.is_empty() {
            self.sample_span = None;
            self.sample_clip = None;
        }
        self.samples_shown = shown;
        self.want_media();
        let gifs = self.show_gifs();
        let videos = self.show_videos();
        gifs || videos
    }
}
