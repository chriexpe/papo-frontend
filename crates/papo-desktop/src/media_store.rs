//! Received media as it loads (`docs/design.md` §14.4, `docs/papo-desktop.md` §5): for each
//! attachment a view draws, its still picture (the server's thumbnail, then the original when
//! the decoded thumbnail is not sharp in the box it draws in), a GIF's animation while it shows,
//! and what is kept warm once it no longer shows, bounded in decoded bytes.
//!
//! Pure: it decides which reads and downloads to start and keeps what landed. Reading the SDK's
//! held copy and decoding it take one of [`DECODE_SLOTS`]; a download takes none (the SDK admits
//! downloads), and its picture is read again once the SDK holds it. The work runs off the UI
//! thread in `shell::received_media`, and the drawing is `message_media`'s. Views read
//! [`MediaView`], a cheap snapshot. The budgets and what stays warm are `budgets`'.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use rune::{Image, ImageId};

mod budgets;
mod view;
pub(crate) use budgets::Budgets;
pub(crate) use view::{
    Fetch, Job, MediaKey, MediaOf, MediaView, Phase, Want, attachment_id, decoded_bytes,
};

/// Pictures read and decoding at once: the encoded bytes held between the SDK's read and
/// Rune's decoders, which run at most four at a time, so more would only wait there holding
/// their bytes. Downloads are the SDK's to admit and hold no slot.
const DECODE_SLOTS: usize = 4;

/// How far an attachment's still has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Still {
    /// Nothing asked yet.
    Unasked,
    /// The thumbnail is coming; once decoded it says whether the original follows.
    Thumbnail,
    /// The original is coming (after a thumbnail, or without one).
    Original,
    /// Done, or failed.
    Settled,
}

/// One attachment's progress and when it was last drawn.
struct Progress {
    still: Still,
    want: Want,
    /// The last tick a view wanted it.
    used: u64,
    /// The animation's live decoded bytes, once it landed.
    animated_bytes: u64,
    /// The box's longer side in device pixels the still was asked for: a box much larger
    /// asks again.
    asked_px: f32,
    /// The box's longer side in device pixels the animation was asked for: a box much larger
    /// asks again so a growing window or Image size setting stays sharp.
    asked_anim_px: f32,
    /// The animation could not be fetched or decoded: it is not asked for again.
    animation_failed: bool,
    /// Window clock timestamp when this entry's still left the wanted set (for warm TTL).
    still_idle_since_s: Option<f64>,
    /// Window clock timestamp when this entry's animation stopped animating (for warm TTL).
    anim_idle_since_s: Option<f64>,
}

/// How much larger a box must grow before its picture is fetched and decoded again.
const REDECODE_GROWTH: f32 = 1.25;

/// The most one in-flight animation is reserved against the animating budget before Rune
/// reports its `decoded_bytes()`: an admission estimate, reconciled when the animation lands,
/// not a bound (a streamed animation also keeps its encoded file and decoder canvas).
const PRE_DECODE_ANIM_CAP_BYTES: u64 = 4 * 1024 * 1024;

/// Received media's state.
#[derive(Default)]
pub(crate) struct MediaStore {
    budgets: Budgets,
    view: MediaView,
    progress: HashMap<MediaKey, Progress>,
    /// What the shown views want now.
    wanted: HashSet<MediaKey>,
    /// GIFs the views would animate now (at least half visible, or hovered with the setting off).
    showing: Vec<MediaKey>,
    /// Reads waiting for a decode slot.
    queue: VecDeque<Job>,
    /// Reads holding a decode slot.
    in_flight: HashSet<(MediaKey, Fetch)>,
    /// Downloads the SDK is making, holding no slot; their pictures are read once they land.
    downloading: HashSet<(MediaKey, Fetch)>,
    /// Estimated bytes reserved for in-flight animation decodes, reconciled on `landed`/`dropped`.
    in_flight_anim_bytes: HashMap<MediaKey, u64>,
    tick: u64,
    last_version: u64,
}

impl MediaStore {
    /// A store keeping at most `budgets`.
    #[cfg(test)]
    pub(crate) fn with_budgets(budgets: Budgets) -> MediaStore {
        MediaStore {
            budgets,
            ..MediaStore::default()
        }
    }

    /// What views read.
    pub(crate) fn view(&self) -> MediaView {
        self.view.clone()
    }

    /// The shown views draw `wants` now (visible and near rows); anything else is no longer
    /// wanted. Starts what each needs and returns the fetches to run.
    pub(crate) fn want(&mut self, wants: impl IntoIterator<Item = Want>) -> Vec<Job> {
        self.tick += 1;
        let tick = self.tick;
        self.wanted.clear();
        for want in wants {
            self.wanted.insert(want.key);
            let progress = self.progress.entry(want.key).or_insert(Progress {
                still: Still::Unasked,
                want,
                used: tick,
                animated_bytes: 0,
                asked_px: 0.0,
                asked_anim_px: 0.0,
                animation_failed: false,
                still_idle_since_s: None,
                anim_idle_since_s: None,
            });
            progress.used = tick;
            progress.want = want;
            progress.still_idle_since_s = None;
            // A larger Image size, window or scale: the picture is asked for at the new size,
            // the one it has drawing until then.
            if progress.still == Still::Settled && want.box_px > progress.asked_px * REDECODE_GROWTH
            {
                progress.still = Still::Unasked;
            }
            if progress.still == Still::Unasked {
                progress.asked_px = want.box_px;
                progress.still = first_step(&want);
                self.queue
                    .push_back(read(&want, first_fetch(progress.still)));
            }
        }
        self.queue_animations();
        self.prune();
        self.next_jobs()
    }

    /// GIFs `showing` are at least half visible (or hovered with Animate GIFs off), most
    /// visible first: those that fit the animating budget animate. Returns the fetches to run.
    pub(crate) fn show_gifs(&mut self, showing: Vec<MediaKey>) -> Vec<Job> {
        // Reported on every scrolled frame: the same GIFs showing with nothing to ask is
        // nothing to do.
        let queued = self.queue.len();
        let same = showing == self.showing;
        self.showing = showing;
        self.queue_animations();
        if same && self.queue.len() == queued {
            return Vec::new();
        }
        self.settle_animating();
        self.prune();
        self.next_jobs()
    }

    /// Asks for the animation of each showing GIF that has none yet (or whose box grew past
    /// [`REDECODE_GROWTH`]), is wanted, and has not failed: whichever of its row and its place
    /// came first.
    fn queue_animations(&mut self) {
        for key in self.showing.clone() {
            let Some(progress) = self.progress.get(&key) else {
                continue;
            };
            let has_animation = self
                .view
                .drawn
                .get(&key)
                .is_some_and(|drawn| drawn.animated.is_some());
            let grew = has_animation
                && progress.asked_anim_px > 0.0
                && progress.want.box_px > progress.asked_anim_px * REDECODE_GROWTH;
            let asked = self.running(key, Fetch::Animation)
                || self
                    .queue
                    .iter()
                    .any(|job| job.key == key && job.fetch == Fetch::Animation);
            if (!has_animation || grew) && !asked && !progress.animation_failed {
                self.queue.push_back(read(&progress.want, Fetch::Animation));
            }
        }
    }

    /// Jobs that were handed out but never started (the SDK was not there): their slots are
    /// free again and their pictures are asked for anew.
    pub(crate) fn dropped(&mut self, jobs: &[Job]) {
        for job in jobs {
            self.in_flight.remove(&(job.key, job.fetch));
            self.downloading.remove(&(job.key, job.fetch));
            if job.fetch == Fetch::Animation {
                self.in_flight_anim_bytes.remove(&job.key);
            }
            if let Some(progress) = self.progress.get_mut(&job.key)
                && job.fetch != Fetch::Animation
                && progress.still != Still::Settled
            {
                progress.still = Still::Unasked;
            }
        }
    }

    /// In-flight jobs whose row or GIF is no longer wanted/showing and can be cancelled early.
    pub(crate) fn obsolete_in_flight(&self) -> Vec<(MediaKey, Fetch)> {
        self.in_flight
            .iter()
            .chain(&self.downloading)
            .copied()
            .filter(|(key, fetch)| match fetch {
                Fetch::Animation => !self.showing.contains(key),
                Fetch::Thumbnail | Fetch::Original => !self.wanted.contains(key),
            })
            .collect()
    }

    /// Releases a cancelled in-flight job so its slot and budget reservation are freed immediately.
    /// If the row or GIF became wanted/showing again before cancellation completed, it is
    /// re-enqueued immediately so it never gets stuck unloaded.
    pub(crate) fn cancelled(&mut self, job: Job) -> Vec<Job> {
        self.in_flight.remove(&(job.key, job.fetch));
        self.downloading.remove(&(job.key, job.fetch));
        if job.fetch == Fetch::Animation {
            self.in_flight_anim_bytes.remove(&job.key);
            if self.showing.contains(&job.key) {
                self.queue_animations();
            }
        } else if let Some(progress) = self.progress.get_mut(&job.key)
            && progress.still != Still::Settled
        {
            progress.still = Still::Unasked;
            if self.wanted.contains(&job.key) {
                progress.asked_px = progress.want.box_px;
                progress.still = first_step(&progress.want);
                self.queue
                    .push_back(read(&progress.want, first_fetch(progress.still)));
            }
        }
        self.next_jobs()
    }

    /// Fetch `job` ended with `image` (none when it failed); `animated_bytes` is an animation's
    /// live decoded size as reported by Rune. Returns the fetches to run next.
    pub(crate) fn landed(
        &mut self,
        job: Job,
        image: Option<Image>,
        animated_bytes: u64,
    ) -> Vec<Job> {
        self.in_flight.remove(&(job.key, job.fetch));
        self.downloading.remove(&(job.key, job.fetch));
        if job.fetch == Fetch::Animation {
            self.in_flight_anim_bytes.remove(&job.key);
        }
        let Some(progress) = self.progress.get_mut(&job.key) else {
            // Pruned meanwhile: nothing draws it.
            return self.next_jobs();
        };
        let failed = image.as_ref().is_none_or(|image| image.error().is_some());
        let mut follow = None;
        match job.fetch {
            Fetch::Thumbnail => {
                // A failed thumbnail falls back on the original; one that is not sharp where it
                // draws is followed by it, unless the picture is hidden (it draws blurred).
                let sharp = image
                    .as_ref()
                    .and_then(Image::size)
                    .is_some_and(|[width, height]| sharp_in(&progress.want, width, height));
                if failed || !(sharp || progress.want.hidden) {
                    progress.still = Still::Original;
                    follow = Some(read(&progress.want, Fetch::Original));
                } else {
                    progress.still = Still::Settled;
                }
            }
            Fetch::Original => progress.still = Still::Settled,
            Fetch::Animation => {
                progress.asked_anim_px = job.box_px;
                progress.animated_bytes = animated_bytes;
                progress.animation_failed = failed;
            }
        }
        self.last_version += 1;
        let version = self.last_version;
        let drawn = Arc::make_mut(&mut self.view.drawn)
            .entry(job.key)
            .or_default();
        drawn.version = version;
        match (job.fetch, image.filter(|_| !failed)) {
            (Fetch::Animation, Some(image)) => drawn.animated = Some(image),
            (_, Some(image)) => drawn.still = Some(image),
            // A failed thumbnail waits for the original; a failed animation leaves the still.
            (Fetch::Thumbnail | Fetch::Animation, None) => {}
            (Fetch::Original, None) => drawn.failed = drawn.still.is_none(),
        }
        if let Some(follow) = follow {
            self.queue.push_back(follow);
        }
        self.queue_animations();
        self.settle_animating();
        self.prune();
        self.next_jobs()
    }

    /// Read `job` found no copy held by the SDK: its slot is free, and it downloads instead.
    /// Returns the download, then the reads that take its slot.
    pub(crate) fn missed(&mut self, mut job: Job) -> Vec<Job> {
        self.in_flight.remove(&(job.key, job.fetch));
        if job.fetch == Fetch::Animation {
            self.in_flight_anim_bytes.remove(&job.key);
        }
        job.phase = Phase::Download;
        self.downloading.insert((job.key, job.fetch));
        let mut jobs = vec![job];
        jobs.extend(self.next_jobs());
        jobs
    }

    /// Download `job` landed in the SDK: its picture is read next, ahead of the reads queued
    /// since, when it is still wanted. Returns the reads to start.
    pub(crate) fn downloaded(&mut self, mut job: Job) -> Vec<Job> {
        self.downloading.remove(&(job.key, job.fetch));
        job.phase = Phase::Read;
        self.queue.push_front(job);
        self.next_jobs()
    }

    /// Whether `fetch` of `key` reads or downloads now.
    fn running(&self, key: MediaKey, fetch: Fetch) -> bool {
        self.in_flight.contains(&(key, fetch)) || self.downloading.contains(&(key, fetch))
    }

    /// Retry on a picture that failed: it is asked for again.
    pub(crate) fn retry(&mut self, key: MediaKey) -> Vec<Job> {
        let Some(progress) = self.progress.get_mut(&key) else {
            return Vec::new();
        };
        progress.still = Still::Unasked;
        let want = progress.want;
        if let Some(drawn) = Arc::make_mut(&mut self.view.drawn).get_mut(&key) {
            self.last_version += 1;
            drawn.failed = false;
            drawn.version = self.last_version;
        }
        let wants: Vec<Want> = self
            .wanted
            .iter()
            .filter_map(|key| self.progress.get(key).map(|progress| progress.want))
            .chain((!self.wanted.contains(&key)).then_some(want))
            .collect();
        self.want(wants)
    }

    /// The reads to start now: queued ones still wanted, up to [`DECODE_SLOTS`], admitting
    /// animations only while estimated active + in-flight bytes fit within the animating budget.
    fn next_jobs(&mut self) -> Vec<Job> {
        let mut jobs = Vec::new();
        let mut kept = VecDeque::new();
        let mut reserved_anim = self.active_and_reserved_anim_bytes();
        while let Some(mut job) = self.queue.pop_front() {
            let still_wanted = match job.fetch {
                Fetch::Animation => self.showing.contains(&job.key),
                Fetch::Thumbnail | Fetch::Original => self.wanted.contains(&job.key),
            };
            if !still_wanted {
                // Its row left before the fetch started: it starts again if it returns.
                if let Some(progress) = self.progress.get_mut(&job.key)
                    && job.fetch != Fetch::Animation
                    && progress.still != Still::Settled
                {
                    progress.still = Still::Unasked;
                }
                continue;
            }
            // The same fetch already runs (it was asked again after being let go): it lands.
            if self.running(job.key, job.fetch)
                || jobs
                    .iter()
                    .any(|other: &Job| other.key == job.key && other.fetch == job.fetch)
            {
                continue;
            }
            if self.in_flight.len() + jobs.len() >= DECODE_SLOTS {
                kept.push_back(job);
                continue;
            }
            if let Some(progress) = self.progress.get(&job.key) {
                job.box_pt = progress.want.box_pt;
                job.box_px = progress.want.box_px;
            }
            if job.fetch == Fetch::Animation {
                if self.budgets.animating_bytes == 0 {
                    // Animation budget disabled: do not waste CPU/RAM decoding an animation.
                    continue;
                }
                let estimate = self.estimated_anim_bytes(job.key);
                if reserved_anim > 0
                    && reserved_anim.saturating_add(estimate) > self.budgets.animating_bytes
                {
                    // Budget currently full: defer without launching transient over-budget decodes.
                    kept.push_back(job);
                    continue;
                }
                reserved_anim = reserved_anim.saturating_add(estimate);
                self.in_flight_anim_bytes.insert(job.key, estimate);
            }
            jobs.push(job);
        }
        self.queue = kept;
        for job in &jobs {
            self.in_flight.insert((job.key, job.fetch));
        }
        jobs
    }

    /// Current decoded bytes of `key`'s retained animation, reading Rune's live figure for real
    /// animated images (so streaming buffers are reflected dynamically) and falling back to the
    /// landed byte count otherwise.
    pub(super) fn live_animated_bytes(&self, key: MediaKey) -> u64 {
        if let Some(image) = self
            .view
            .drawn
            .get(&key)
            .and_then(|drawn| drawn.animated.as_ref())
            && image.is_animated()
        {
            return decoded_bytes(image);
        }
        self.progress
            .get(&key)
            .map_or(0, |progress| progress.animated_bytes)
    }

    /// The Rune image `key` animates with, when it has one. Keys showing the same content (the
    /// same bytes at the same box) share one content-addressed image, so budgets count each
    /// image once.
    pub(super) fn animated_image_id(&self, key: MediaKey) -> Option<ImageId> {
        self.view
            .drawn
            .get(&key)
            .and_then(|drawn| drawn.animated.as_ref())
            .map(Image::id)
    }

    /// `key`'s live animated bytes, or none when its image is already in `counted`.
    pub(super) fn uncounted_animated_bytes(
        &self,
        key: MediaKey,
        counted: &HashSet<ImageId>,
    ) -> u64 {
        if self
            .animated_image_id(key)
            .is_some_and(|id| counted.contains(&id))
        {
            return 0;
        }
        self.live_animated_bytes(key)
    }

    /// Live animating bytes, each image once, plus bytes reserved for in-flight animation
    /// decodes.
    fn active_and_reserved_anim_bytes(&self) -> u64 {
        let mut counted = HashSet::new();
        let active = self.view.animating.iter().fold(0u64, |acc, key| {
            let bytes = self.uncounted_animated_bytes(*key, &counted);
            counted.extend(self.animated_image_id(*key));
            acc.saturating_add(bytes)
        });
        let in_flight = self
            .in_flight_anim_bytes
            .values()
            .copied()
            .fold(0u64, u64::saturating_add);
        active.saturating_add(in_flight)
    }

    /// The admission estimate for `key`'s animation before it decodes, from its drawn box
    /// size, at most [`PRE_DECODE_ANIM_CAP_BYTES`].
    fn estimated_anim_bytes(&self, key: MediaKey) -> u64 {
        let px = self
            .progress
            .get(&key)
            .map_or(0.0, |progress| progress.want.box_px);
        if !px.is_finite() || px <= 0.0 {
            return PRE_DECODE_ANIM_CAP_BYTES.min(self.budgets.animating_bytes);
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "box_px is positive and bounded by window size"
        )]
        let side = u64::from((px.ceil().min(4096.0)) as u32);
        // Frame 0 with its mips (about 4/3 of a frame) and one more frame being shown.
        let one_frame_with_mips = side.saturating_mul(side).saturating_mul(16) / 3;
        one_frame_with_mips
            .saturating_mul(2)
            .clamp(1, PRE_DECODE_ANIM_CAP_BYTES)
    }
}

/// The first fetch for `want`: its thumbnail when it has one, else the original.
fn first_step(want: &Want) -> Still {
    if want.thumbnail {
        Still::Thumbnail
    } else {
        Still::Original
    }
}

/// The fetch a still at `still` asks for.
fn first_fetch(still: Still) -> Fetch {
    match still {
        Still::Original => Fetch::Original,
        _ => Fetch::Thumbnail,
    }
}

/// A read of `fetch` for `want`, at its decode size.
fn read(want: &Want, fetch: Fetch) -> Job {
    Job {
        key: want.key,
        fetch,
        phase: Phase::Read,
        box_pt: want.box_pt,
        box_px: want.box_px,
    }
}

/// Whether a picture decoded to `width` × `height` pixels is sharp where `want` draws it.
fn sharp_in(want: &Want, width: u32, height: u32) -> bool {
    papo_sdk_ui::sharp_enough(
        (width, height),
        want.drawn.width_pt,
        want.drawn.height_pt,
        want.drawn.fit,
        want.scale,
    )
}

#[cfg(test)]
mod tests;
