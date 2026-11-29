//! How much received media keeps (`docs/papo-desktop.md` §5): which GIFs animate within their
//! budget, and which stills and animations no view draws stay warm, in decoded bytes, most
//! recently drawn first. The rest of the rules are `media_store`'s.

use std::collections::HashSet;
use std::sync::Arc;

use super::{MediaKey, MediaStore, Progress, decoded_bytes};

/// Decoded bytes of stills no view draws that are kept for a quick return.
const STILL_WARM_BYTES: u64 = 48 * 1024 * 1024;

/// Decoded bytes of animations that no longer animate, kept for a quick return.
const ANIMATED_WARM_BYTES: u64 = 64 * 1024 * 1024;

/// Decoded bytes all animating GIFs may take together; past it, the later ones show still.
const ANIMATING_BYTES: u64 = 256 * 1024 * 1024;

/// How long an offscreen warm animation stays retained before releasing its buffers.
pub(crate) const WARM_ANIMATION_TTL_S: f64 = 30.0;

/// How long an offscreen warm still stays retained before releasing its decoded pixels.
pub(crate) const WARM_STILL_TTL_S: f64 = 120.0;

/// How many decoded bytes each set may keep.
#[derive(Clone, Copy, Debug)]
#[expect(
    clippy::struct_field_names,
    reason = "each budget is in bytes, which its name carries"
)]
pub(crate) struct Budgets {
    pub(crate) still_warm_bytes: u64,
    pub(crate) animated_warm_bytes: u64,
    pub(crate) animating_bytes: u64,
}

impl Default for Budgets {
    fn default() -> Budgets {
        Budgets {
            still_warm_bytes: STILL_WARM_BYTES,
            animated_warm_bytes: ANIMATED_WARM_BYTES,
            animating_bytes: ANIMATING_BYTES,
        }
    }
}

impl MediaStore {
    /// Which showing GIFs animate: those with an animation, in order, while they fit (an image
    /// two of them share counted once).
    pub(super) fn settle_animating(&mut self) {
        let mut total: u64 = 0;
        let mut animating = HashSet::new();
        let mut counted = HashSet::new();
        for key in &self.showing {
            let has_animation = self
                .view
                .drawn
                .get(key)
                .is_some_and(|drawn| drawn.animated.is_some());
            let bytes = self.uncounted_animated_bytes(*key, &counted);
            if has_animation && total.saturating_add(bytes) <= self.budgets.animating_bytes {
                total = total.saturating_add(bytes);
                animating.insert(*key);
                counted.extend(self.animated_image_id(*key));
            }
        }
        for key in &animating {
            if let Some(progress) = self.progress.get_mut(key) {
                progress.anim_idle_since_s = None;
            }
        }
        if *self.view.animating != animating {
            self.view.animating = Arc::new(animating);
        }
    }

    /// Releases what no view draws past the warm budgets, the least recently drawn first.
    pub(super) fn prune(&mut self) {
        let mut idle: Vec<(u64, MediaKey)> = self
            .progress
            .iter()
            .filter(|(key, _)| !self.wanted.contains(key))
            .map(|(key, progress)| (progress.used, *key))
            .collect();
        // Most recent first: they keep their place in the warm set.
        idle.sort_unstable_by_key(|(used, _)| std::cmp::Reverse(*used));
        let mut still_bytes: u64 = 0;
        let mut animated_bytes: u64 = 0;
        let mut release_still = Vec::new();
        let mut release_animation = Vec::new();
        for (_, key) in idle {
            // Never drawn, or nothing to draw (it failed): forget it, so it starts again if it
            // returns.
            let Some(still) = self
                .view
                .drawn
                .get(&key)
                .and_then(|drawn| drawn.still.as_ref())
            else {
                release_still.push(key);
                continue;
            };
            let bytes = decoded_bytes(still);
            if still_bytes.saturating_add(bytes) <= self.budgets.still_warm_bytes {
                still_bytes = still_bytes.saturating_add(bytes);
            } else {
                release_still.push(key);
            }
        }
        // Idle animations stay warm most recently drawn first; an image an animating GIF
        // shares is already paid for.
        let mut counted: HashSet<_> = self
            .view
            .animating
            .iter()
            .filter_map(|key| self.animated_image_id(*key))
            .collect();
        let mut animated: Vec<(&MediaKey, &Progress)> = self.progress.iter().collect();
        animated.sort_unstable_by_key(|(_, progress)| std::cmp::Reverse(progress.used));
        for (key, _) in animated {
            let has_animation = self
                .view
                .drawn
                .get(key)
                .is_some_and(|drawn| drawn.animated.is_some());
            if !has_animation || self.view.animating.contains(key) {
                continue;
            }
            let bytes = self.uncounted_animated_bytes(*key, &counted);
            if animated_bytes.saturating_add(bytes) <= self.budgets.animated_warm_bytes {
                animated_bytes = animated_bytes.saturating_add(bytes);
                counted.extend(self.animated_image_id(*key));
            } else {
                release_animation.push(*key);
            }
        }
        if release_still.is_empty() && release_animation.is_empty() {
            return;
        }
        let drawn = Arc::make_mut(&mut self.view.drawn);
        for key in release_animation {
            if let Some(entry) = drawn.get_mut(&key) {
                entry.animated = None;
            }
            if let Some(progress) = self.progress.get_mut(&key) {
                progress.animated_bytes = 0;
                progress.anim_idle_since_s = None;
            }
        }
        for key in release_still {
            drawn.remove(&key);
            self.progress.remove(&key);
        }
    }

    /// Expires idle warm animations past [`WARM_ANIMATION_TTL_S`] and idle warm stills past
    /// [`WARM_STILL_TTL_S`] at window clock `now_s`. Returns `(evicted_any, next_due_s)` so the
    /// caller can schedule a single wake when the oldest warm entry will expire.
    pub(crate) fn expire_warm(&mut self, now_s: f64) -> (bool, Option<f64>) {
        if !now_s.is_finite() {
            return (false, None);
        }
        let mut release_animation = Vec::new();
        let mut release_still = Vec::new();
        let mut next_due_s: Option<f64> = None;
        let mut track_due = |due_s: f64| {
            next_due_s = Some(next_due_s.map_or(due_s, |prev| prev.min(due_s)));
        };

        for (key, progress) in &mut self.progress {
            let has_animation = self
                .view
                .drawn
                .get(key)
                .is_some_and(|drawn| drawn.animated.is_some());
            if has_animation && !self.view.animating.contains(key) {
                let since = progress.anim_idle_since_s.get_or_insert(now_s);
                if *since > now_s {
                    *since = now_s;
                }
                let due = *since + WARM_ANIMATION_TTL_S;
                if now_s >= due {
                    release_animation.push(*key);
                } else {
                    track_due(due);
                }
            } else {
                progress.anim_idle_since_s = None;
            }

            let has_still = self.view.drawn.contains_key(key);
            if has_still && !self.wanted.contains(key) {
                let since = progress.still_idle_since_s.get_or_insert(now_s);
                if *since > now_s {
                    *since = now_s;
                }
                let due = *since + WARM_STILL_TTL_S;
                if now_s >= due {
                    release_still.push(*key);
                } else {
                    track_due(due);
                }
            } else {
                progress.still_idle_since_s = None;
            }
        }

        if release_animation.is_empty() && release_still.is_empty() {
            return (false, next_due_s);
        }
        let drawn = Arc::make_mut(&mut self.view.drawn);
        for key in release_animation {
            if let Some(entry) = drawn.get_mut(&key) {
                entry.animated = None;
            }
            if let Some(progress) = self.progress.get_mut(&key) {
                progress.animated_bytes = 0;
                progress.anim_idle_since_s = None;
            }
        }
        for key in release_still {
            drawn.remove(&key);
            self.progress.remove(&key);
        }
        (true, next_due_s)
    }
}
