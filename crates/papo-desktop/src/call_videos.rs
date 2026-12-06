//! The client's call's videos on screen (`docs/design.md` §17.2, §17.9): one presenter
//! (`call_video::CallVideo`) per person's camera or screen in the call, and one for your own
//! camera's preview, which your tile and an in-call Test camera share. Every view of a video
//! draws its presenter's one surface, so moving a video between views never restarts it.
//!
//! - A person's video is bound through the SDK once, when they first have it on in this call, and
//!   kept until they leave the call or the call ends (the SDK revokes it then): turning their
//!   camera off and on again reuses it. Receiving it is the interest's, which follows what is on
//!   screen (`set_video_interest`), never the binding: a video nobody shows isn't received.
//! - Your preview is bound only while something shows it (your tile while your camera is on, or
//!   Test camera): a bound preview holds the camera open. Each binding is a new destination: a
//!   revoked one never takes frames again.
//!
//! Every command names the call it was made for; the control task drops it if that call is no
//! longer the client's. Owns the presenters and what is asked of the SDK for them; what shows
//! where, and so what is wanted, is the views' and the shell's.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use papo_call::CpuVideoDestination;
use papo_sdk::{
    AccountId, CallAttemptId, Uuid, VideoDestination, VideoDestinationId, VideoKind, VideoTarget,
};
use papo_sdk_ui::ActiveCallView;

use crate::call::shown::Person;
use crate::call_layout::{NO_PICTURE_ASPECT, tile_aspect};
use crate::call_video::CallVideo;

/// What is asked of the SDK for the call's videos.
#[derive(Clone)]
pub(crate) enum VideoCommand {
    /// Show `participant`'s `kind` in `destination`.
    Bind {
        participant: Uuid,
        kind: VideoKind,
        destination: Arc<dyn VideoDestination>,
    },
    /// Stop showing `participant`'s `kind` (they left the call).
    Unbind { participant: Uuid, kind: VideoKind },
    /// Receive these videos, and no others.
    Interest(Vec<VideoTarget>),
    /// Show your camera in `destination`, or stop (`None`).
    Preview(Option<Arc<dyn VideoDestination>>),
}

impl std::fmt::Debug for VideoCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VideoCommand::Bind {
                participant,
                kind,
                destination,
            } => f
                .debug_struct("Bind")
                .field("participant", participant)
                .field("kind", kind)
                .field("destination", &destination.id())
                .finish(),
            VideoCommand::Unbind { participant, kind } => f
                .debug_struct("Unbind")
                .field("participant", participant)
                .field("kind", kind)
                .finish(),
            VideoCommand::Interest(targets) => f.debug_tuple("Interest").field(targets).finish(),
            VideoCommand::Preview(destination) => f
                .debug_tuple("Preview")
                .field(&destination.as_ref().map(|destination| destination.id()))
                .finish(),
        }
    }
}

/// A video command for the call `account` and `attempt` were.
pub(crate) type FencedVideoCommand = (AccountId, CallAttemptId, VideoCommand);

/// What the views want of the call's videos now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wanted {
    /// Something shows your camera: your tile, or Test camera.
    pub(crate) preview: bool,
    /// Your camera drawn as a mirror (your tile) rather than as others see it (Test camera's
    /// "What others see").
    pub(crate) mirrored: bool,
    /// The people's videos on screen, in the views' order.
    pub(crate) interest: Vec<VideoTarget>,
}

/// One of the call's videos, as the views name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum VideoKey {
    /// A person's camera or screen.
    Person(Uuid, VideoKind),
    /// Your camera.
    Preview,
}

impl VideoKey {
    /// The video `tile` of `person` shows, and whether it is on.
    pub(crate) fn of(tile: crate::call_spotlight::TileKey, person: &Person) -> (VideoKey, bool) {
        match tile.kind {
            VideoKind::Screen => (
                VideoKey::Person(tile.user, VideoKind::Screen),
                person.sharing,
            ),
            VideoKind::Camera if person.you => (VideoKey::Preview, person.camera),
            VideoKind::Camera => (
                VideoKey::Person(tile.user, VideoKind::Camera),
                person.camera,
            ),
        }
    }
}

/// How long a person's picture may go without a frame before it counts as stuck (§17.2).
pub(crate) const STUCK_AFTER: Duration = Duration::from_secs(2);

/// What a refresh found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Refresh {
    /// A picture came, went, changed shape or got stuck or unstuck: redraw.
    pub(crate) changed: bool,
    /// When a picture shown now gets stuck if no frame comes: wake then.
    pub(crate) wake_at: Option<Instant>,
}

/// A presenter's picture as the views drew it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drawn {
    /// Its shape as a tile takes it; `None` without a picture.
    shape: Option<f32>,
    stuck: bool,
}

/// `video`'s picture's shape as a tile takes it, while it has one.
fn shape(video: &CallVideo) -> Option<f32> {
    video
        .picture_aspect()
        .map(|aspect| tile_aspect(Some(aspect)))
}

/// The call's presenters.
#[derive(Default)]
pub(crate) struct CallVideos {
    /// The call they belong to.
    call: Option<(AccountId, CallAttemptId)>,
    people: BTreeMap<(Uuid, VideoKind), CallVideo>,
    preview: Option<CallVideo>,
    /// The interest last asked for.
    interest: Option<Vec<VideoTarget>>,
    /// Numbers destinations, so each is told apart in the SDK's views and logs.
    destinations_made: u64,
    /// Each presenter's picture as the views last drew it.
    drawn: BTreeMap<VideoKey, Drawn>,
    /// The shape each video's picture last had, kept while its source stays on in this call
    /// (just a shape: no frame is kept). A video not received has no picture, so its tile's
    /// place is still judged by the shape it showed (`tile_shape`).
    shapes: BTreeMap<VideoKey, f32>,
    waker: Option<rune::Waker>,
}

impl CallVideos {
    /// The window starts: a frame landing on a surface redraws it.
    pub(crate) fn set_waker(&mut self, waker: rune::Waker) {
        self.waker = Some(waker);
    }

    /// What redraws the window when a frame lands, once the window started.
    pub(crate) fn waker(&self) -> Option<rune::Waker> {
        self.waker.clone()
    }

    /// The shape `tile` of `person` is drawn and placed at (`call_layout::tile_aspect`): its
    /// picture's while it has one, else the one it last had while on in this call, else square
    /// (a camera off, or no frame yet).
    pub(crate) fn tile_shape(&self, tile: crate::call_spotlight::TileKey, person: &Person) -> f32 {
        let (key, on) = VideoKey::of(tile, person);
        let live = self.video(key).and_then(shape);
        on.then(|| live.or_else(|| self.shapes.get(&key).copied()))
            .flatten()
            .unwrap_or(NO_PICTURE_ASPECT)
    }

    /// The presenter of `key`, if there is one.
    pub(crate) fn video(&self, key: VideoKey) -> Option<&CallVideo> {
        match key {
            VideoKey::Person(user, kind) => self.people.get(&(user, kind)),
            VideoKey::Preview => self.preview.as_ref(),
        }
    }

    /// Brings the presenters in step with the client's call (`active`, `None` when there is
    /// none) and with what the views want; returns what to ask of the SDK, in order.
    pub(crate) fn reconcile(
        &mut self,
        active: Option<&ActiveCallView>,
        wanted: &Wanted,
    ) -> Vec<FencedVideoCommand> {
        let Some(active) = active else {
            self.forget_call();
            return Vec::new();
        };
        let call = (active.account, active.attempt);
        if self.call != Some(call) {
            // The SDK revoked the earlier call's destinations at its end; a call starts wanting
            // no video.
            self.forget_call();
            self.call = Some(call);
            self.interest = Some(Vec::new());
        }
        let mut commands = Vec::new();
        self.people_in_step(active, &mut commands);
        self.preview_in_step(wanted, &mut commands);
        // Only what is bound can be received; the order is the views', deduplicated. Reordering
        // the same set changes nothing in the SDK's planner, so it emits no command.
        let mut interest: Vec<VideoTarget> = Vec::new();
        for target in wanted.interest.iter().copied() {
            if self.people.contains_key(&(target.participant, target.kind))
                && !interest.contains(&target)
            {
                interest.push(target);
            }
        }
        let changed = self.interest.as_ref().is_none_or(|current| {
            current.len() != interest.len()
                || interest.iter().any(|target| !current.contains(target))
        });
        if changed {
            self.interest = Some(interest.clone());
            commands.push(VideoCommand::Interest(interest));
        }
        commands
            .into_iter()
            .map(|command| (call.0, call.1, command))
            .collect()
    }

    /// The window's poll at `now`: whether a presenter's picture came, went, changed shape (as
    /// tiles take it, so a frame a pixel narrower changes nothing) or got stuck or unstuck since
    /// the views last drew; and when, with no frame coming, a picture shown now gets stuck, to
    /// wake for it then. A person's camera is stuck [`STUCK_AFTER`] after its last frame; a
    /// screen never is (a still screen sends frames only when it changes, so silence says
    /// nothing), nor is your preview.
    pub(crate) fn refresh(&mut self, now: Instant) -> Refresh {
        let mut wake_at: Option<Instant> = None;
        let mut now_drawn: BTreeMap<VideoKey, Drawn> = BTreeMap::new();
        for (&(user, kind), video) in &self.people {
            let shape = shape(video);
            let stuck_at = shape
                .filter(|_| kind == VideoKind::Camera)
                .and_then(|_| video.last_frame_at())
                .map(|last| last + STUCK_AFTER);
            let stuck = stuck_at.is_some_and(|at| at <= now);
            if let Some(at) = stuck_at.filter(|_| !stuck) {
                wake_at = Some(wake_at.map_or(at, |soonest| soonest.min(at)));
            }
            now_drawn.insert(VideoKey::Person(user, kind), Drawn { shape, stuck });
        }
        if let Some(preview) = &self.preview {
            let drawn = Drawn {
                shape: shape(preview),
                stuck: false,
            };
            now_drawn.insert(VideoKey::Preview, drawn);
        }
        for (key, drawn) in &now_drawn {
            if let Some(shape) = drawn.shape {
                self.shapes.insert(*key, shape);
            }
        }
        let changed = now_drawn != self.drawn;
        self.drawn = now_drawn;
        Refresh { changed, wake_at }
    }

    /// Whether `key`'s picture was stuck when last refreshed: its last frame dims, and its tile
    /// says so.
    pub(crate) fn stuck(&self, key: VideoKey) -> bool {
        self.drawn.get(&key).is_some_and(|drawn| drawn.stuck)
    }

    /// A presenter for each person's video that is on, kept until they leave.
    fn people_in_step(&mut self, active: &ActiveCallView, commands: &mut Vec<VideoCommand>) {
        let me = active.account.user();
        let present: Vec<Uuid> = active
            .participants
            .iter()
            .map(|participant| participant.user)
            .collect();
        let gone: Vec<(Uuid, VideoKind)> = self
            .people
            .keys()
            .copied()
            .filter(|(user, _)| !present.contains(user))
            .collect();
        for (participant, kind) in gone {
            self.people.remove(&(participant, kind));
            commands.push(VideoCommand::Unbind { participant, kind });
        }
        // A shape lasts while its source is on: gone, or turned off, the next may differ.
        self.shapes.retain(|key, _| match *key {
            VideoKey::Person(user, kind) => active.participants.iter().any(|participant| {
                participant.user == user
                    && participant.device.is_some_and(|device| match kind {
                        VideoKind::Camera => device.camera_on,
                        VideoKind::Screen => device.screen_sharing,
                    })
            }),
            VideoKey::Preview => active.settings.camera_on,
        });
        for participant in &active.participants {
            if participant.user == me {
                continue;
            }
            let Some(device) = participant.device else {
                continue;
            };
            let on = [
                (VideoKind::Camera, device.camera_on),
                (VideoKind::Screen, device.screen_sharing),
            ];
            for (kind, _) in on.into_iter().filter(|(_, on)| *on) {
                if self.people.contains_key(&(participant.user, kind)) {
                    continue;
                }
                let (video, destination) = self.presenter(participant.user, kind);
                self.people.insert((participant.user, kind), video);
                commands.push(VideoCommand::Bind {
                    participant: participant.user,
                    kind,
                    destination,
                });
            }
        }
    }

    /// Your preview, bound while wanted and drawn mirrored or not as wanted.
    fn preview_in_step(&mut self, wanted: &Wanted, commands: &mut Vec<VideoCommand>) {
        match (&self.preview, wanted.preview) {
            (None, true) => {
                let me = self.call.map_or(Uuid::nil(), |(account, _)| account.user());
                let (video, destination) = self.presenter(me, VideoKind::Camera);
                self.preview = Some(video);
                commands.push(VideoCommand::Preview(Some(destination)));
            }
            (Some(_), false) => {
                self.preview = None;
                commands.push(VideoCommand::Preview(None));
            }
            (Some(_), true) | (None, false) => {}
        }
        if let Some(preview) = &self.preview {
            preview.set_mirrored(wanted.mirrored);
        }
    }

    /// A new presenter for `participant`'s `kind`, and the destination to bind it with.
    fn presenter(
        &mut self,
        participant: Uuid,
        kind: VideoKind,
    ) -> (CallVideo, Arc<dyn VideoDestination>) {
        self.destinations_made += 1;
        let destination = Arc::new(CpuVideoDestination::new(
            VideoDestinationId::from_raw(self.destinations_made),
            VideoTarget { participant, kind },
        ));
        let video = CallVideo::new(Arc::clone(&destination));
        if let Some(waker) = &self.waker {
            video.surface().set_waker(Arc::clone(waker));
        }
        (video, destination)
    }

    /// The call ended or another began: its presenters go (the SDK revoked their destinations).
    fn forget_call(&mut self) {
        self.call = None;
        self.people.clear();
        self.preview = None;
        self.interest = None;
        self.shapes.clear();
    }
}

#[cfg(test)]
#[path = "call_videos_tests.rs"]
mod tests;
