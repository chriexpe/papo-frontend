//! How tall each call channel's video stage is (`docs/design.md` §17.2: "the edge under it drags
//! to resize, remembered per channel; a double click resets it"), and the stage brought into
//! other conversations, apart from them (Christian, 2026-12-02), on this device, in its
//! settings file through `rune::prefs`: read at launch, saved when a drag is let go.
//!
//! A height is kept as its share of the conversation's height, so it follows the window; it is
//! held between the stage's least height and its largest share when drawn
//! (`design::video_stage_height_at`). Only channels dragged away from the default are kept.
//!
//! Owns the heights and where they are kept; the edge and its drag are the stage's and the
//! shell's.

use std::collections::BTreeMap;

use papo_sdk::Uuid;
use rune::prefs::Prefs;
use serde_json::{Map, Value};

use crate::device_settings::{Remembered, SettingsFile, Write};

/// The heights, as `{ "<channel id>" or "here": <share of the conversation, 0..1> }`.
const HEIGHTS_KEY: &str = "call_stage_heights";

/// Where a dragged height belongs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum StageAt {
    /// A call channel's own stage.
    Channel(Uuid),
    /// The stage brought into another conversation (Show the call here), whichever call.
    Here,
}

/// How "here" is saved.
const HERE: &str = "here";

/// Each channel's video stage height, and where it is saved.
pub(crate) struct CallStageHeights {
    shares: BTreeMap<StageAt, f32>,
    remembered: Remembered,
}

impl Default for CallStageHeights {
    /// None, kept nowhere: before the settings file is read, and in tests.
    fn default() -> CallStageHeights {
        CallStageHeights::read(&Prefs::memory())
    }
}

impl CallStageHeights {
    /// The heights in `prefs`, this device's settings file; an entry that can't be read, or
    /// isn't a share between 0 and 1, is left out (the default height).
    pub(crate) fn read(prefs: &Prefs) -> CallStageHeights {
        let shares = prefs
            .get::<Value>(HEIGHTS_KEY)
            .and_then(|value| value.as_object().map(read_entries))
            .unwrap_or_default();
        CallStageHeights {
            shares,
            remembered: Remembered::new(HEIGHTS_KEY, SettingsFile::of(prefs)),
        }
    }

    /// The stage `at`'s height as a share of the conversation, if it was dragged.
    pub(crate) fn share(&self, at: StageAt) -> Option<f32> {
        self.shares.get(&at).copied()
    }

    /// The stage `at` is `share` of the conversation (while dragged: not saved yet).
    pub(crate) fn set(&mut self, at: StageAt, share: f32) {
        self.shares.insert(at, share.clamp(0.0, 1.0));
    }

    /// The stage `at` goes back to the default height (a double click on the edge).
    pub(crate) fn reset(&mut self, at: StageAt) {
        self.shares.remove(&at);
    }

    /// Saves the heights; the write that saves them, unless one is running (it then follows).
    /// A failed save keeps them for this run.
    pub(crate) fn save(&mut self) -> Option<Write> {
        let entries: Map<String, Value> = self
            .shares
            .iter()
            .map(|(at, share)| {
                let key = match at {
                    StageAt::Channel(channel) => channel.to_string(),
                    StageAt::Here => HERE.to_owned(),
                };
                (key, Value::from(f64::from(*share)))
            })
            .collect();
        self.remembered.remember(Value::Object(entries))
    }

    /// The write waiting behind the running one, if any.
    pub(crate) fn pending_write(&self) -> Option<Write> {
        self.remembered.pending()
    }

    /// The running write landed, or did not; the one to run next.
    pub(crate) fn written(&mut self, ok: bool) -> Option<Write> {
        self.remembered.written(ok)
    }
}

/// The entries of the saved object that read as a channel and a share.
fn read_entries(entries: &Map<String, Value>) -> BTreeMap<StageAt, f32> {
    entries
        .iter()
        .filter_map(|(channel, share)| {
            let at = if channel == HERE {
                StageAt::Here
            } else {
                StageAt::Channel(Uuid::parse_str(channel).ok()?)
            };
            let share = share.as_f64()?;
            #[expect(
                clippy::cast_possible_truncation,
                reason = "a share between 0 and 1, checked next"
            )]
            let share = share as f32;
            (share > 0.0 && share <= 1.0).then_some((at, share))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use papo_sdk::Uuid;
    use rune::prefs::Prefs;

    use super::{CallStageHeights, HEIGHTS_KEY, StageAt};

    #[test]
    fn a_channel_s_height_is_kept_and_read_back_and_a_reset_forgets_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("prefs.json");
        let mut heights = CallStageHeights::read(&Prefs::at(&path));
        let hangout = StageAt::Channel(Uuid::from_u128(7));
        assert_eq!(heights.share(hangout), None);
        heights.set(hangout, 0.6);
        heights.save().expect("a write").run().unwrap();
        assert_eq!(heights.written(true), None);
        assert_eq!(
            CallStageHeights::read(&Prefs::at(&path)).share(hangout),
            Some(0.6)
        );

        heights.reset(hangout);
        heights.save().expect("a write").run().unwrap();
        heights.written(true);
        assert_eq!(
            CallStageHeights::read(&Prefs::at(&path)).share(hangout),
            None
        );
    }

    #[test]
    fn an_entry_that_cannot_be_read_is_left_out() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("prefs.json");
        let prefs = Prefs::at(&path);
        let kept = serde_json::json!({
            Uuid::from_u128(1).to_string(): 0.5,
            Uuid::from_u128(2).to_string(): 3.0,
            Uuid::from_u128(3).to_string(): "tall",
            "not a channel": 0.5,
            "here": 0.6,
        });
        let write =
            crate::device_settings::SettingsFile::of(&prefs).write(vec![(HEIGHTS_KEY, kept)]);
        write.run().unwrap();
        let heights = CallStageHeights::read(&Prefs::at(&path));
        assert_eq!(
            heights.share(StageAt::Channel(Uuid::from_u128(1))),
            Some(0.5)
        );
        assert_eq!(heights.share(StageAt::Channel(Uuid::from_u128(2))), None);
        assert_eq!(heights.share(StageAt::Channel(Uuid::from_u128(3))), None);
        assert_eq!(heights.share(StageAt::Here), Some(0.6), "here, apart");
    }
}
