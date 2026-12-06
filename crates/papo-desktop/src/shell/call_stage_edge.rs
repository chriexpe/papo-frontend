//! The edge under the call's video stage (`docs/design.md` §17.2): a drag resizes the stage,
//! held between its least height and its largest share, saved for its channel when let go
//! (`call_stage_heights`); a cancelled drag puts it back, a double click resets it.
//!
//! Owns the drag; the edge itself is `call_stage`'s.

use rune::{Drag, Key, KeyEvent, Mods, Phase, Tx};

use super::Shell;
use crate::call_stage_heights::StageAt;
use crate::design::{VIDEO_STAGE_MAX_SHARE, VIDEO_STAGE_MIN_PT};

/// Step size in points when resizing the video stage with Up/Down arrow keys.
const KEY_RESIZE_STEP_PT: f32 = 24.0;

/// A channel's stage height before its edge was dragged, put back on a cancel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum HeightWas {
    /// It had been dragged to this share of the conversation.
    Share(f32),
    /// It was the default.
    Default,
}

impl Shell {
    /// The edge under the video stage dragged (§17.2): the stage follows the pointer, held
    /// between its least height and its largest share, and is saved for its channel when let
    /// go; a cancelled drag puts it back, and a double click resets it.
    pub(crate) fn call_stage_dragged(&mut self, drag: &mut Drag, tx: &mut Tx) {
        let Some(channel) = self.stage_channel() else {
            return;
        };
        let conversation_pt = self.conversation_rect[3];
        if conversation_pt <= 0.0 {
            return;
        }
        let heights = &mut self.calls.stage_heights;
        match drag.phase {
            Phase::Down if drag.clicks == 2 => {
                heights.reset(channel);
                self.save_stage_heights(tx);
            }
            Phase::Down => {
                // The height it started at, and what to put back on a cancel.
                drag.data = self.calls.stage_drawn_pt;
                self.calls.stage_drag_was = Some(match heights.share(channel) {
                    Some(share) => HeightWas::Share(share),
                    None => HeightWas::Default,
                });
            }
            // A double click's second press set nothing to move from.
            Phase::Move if self.calls.stage_drag_was.is_none() => {}
            Phase::Move => {
                let height_pt = (drag.data + drag.dy)
                    .max(VIDEO_STAGE_MIN_PT)
                    .min(conversation_pt * VIDEO_STAGE_MAX_SHARE);
                heights.set(channel, height_pt / conversation_pt);
            }
            Phase::Up => {
                let Some(was) = self.calls.stage_drag_was.take() else {
                    return;
                };
                let now = match heights.share(channel) {
                    Some(share) => HeightWas::Share(share),
                    None => HeightWas::Default,
                };
                if drag.cancelled() {
                    match was {
                        HeightWas::Share(share) => heights.set(channel, share),
                        HeightWas::Default => heights.reset(channel),
                    }
                } else if now != was {
                    self.save_stage_heights(tx);
                }
            }
        }
    }

    /// Keyboard resizing on the video stage's edge: Up/Down adjust height by one step, Enter or
    /// 0 resets to the default height.
    pub(crate) fn call_stage_edge_key(&mut self, typed: &KeyEvent, tx: &mut Tx) -> bool {
        if typed.mods != Mods::default() {
            return false;
        }
        let Some(channel) = self.stage_channel() else {
            return false;
        };
        let conversation_pt = self.conversation_rect[3];
        if conversation_pt <= 0.0 {
            return false;
        }
        let delta = match &typed.key {
            Key::Up => Some(-KEY_RESIZE_STEP_PT),
            Key::Down => Some(KEY_RESIZE_STEP_PT),
            Key::Enter => None,
            Key::Text(text) if text == "0" => None,
            _ => return false,
        };
        match delta {
            Some(step) => {
                let base_pt = self.calls.stage_heights.share(channel).map_or_else(
                    || self.calls.stage_drawn_pt.max(VIDEO_STAGE_MIN_PT),
                    |share| crate::design::video_stage_height_at(conversation_pt, share),
                );
                let height_pt = (base_pt + step)
                    .max(VIDEO_STAGE_MIN_PT)
                    .min(conversation_pt * VIDEO_STAGE_MAX_SHARE);
                self.calls
                    .stage_heights
                    .set(channel, height_pt / conversation_pt);
            }
            None => self.calls.stage_heights.reset(channel),
        }
        self.save_stage_heights(tx);
        true
    }

    /// The video stage was laid out at `width_pt` × `height_pt`: updates both measured dimensions
    /// atomically (where a drag of its edge starts) and reconciles video subscription interest so
    /// spotlight overflow visibility stays aligned with rendered tiles.
    pub(crate) fn call_stage_laid_out(&mut self, width_pt: f32, height_pt: f32) {
        let width_changed = self.calls.stage_widths.stage != Some(width_pt);
        let height_changed = (self.calls.stage_drawn_pt - height_pt).abs() > 0.5;
        if width_changed {
            self.calls.stage_widths.stage = Some(width_pt);
        }
        self.calls.stage_drawn_pt = height_pt;
        if width_changed || height_changed {
            self.follow_call_videos();
        }
    }

    /// Where the drawn stage's height belongs: its channel, or here.
    fn stage_channel(&self) -> Option<StageAt> {
        self.drawn_stage()
            .map(super::call_stage_view::DrawnStage::height_at)
    }

    fn save_stage_heights(&mut self, tx: &mut Tx) {
        if let Some(write) = self.calls.stage_heights.save() {
            self.write_stage_heights(write, tx);
        }
    }

    fn write_stage_heights(&mut self, write: crate::device_settings::Write, tx: &mut Tx) {
        self.run_write(
            write,
            |shell, ok, tx| {
                if let Some(next) = shell.calls.stage_heights.written(ok) {
                    shell.write_stage_heights(next, tx);
                }
            },
            tx,
        );
    }
}
