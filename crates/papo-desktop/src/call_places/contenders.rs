//! Who contends for a surface's places, and the room counted for its plan (`docs/design.md`
//! §17.12): others' videos as far as the call receives them, yours always, and voices (talking
//! with the camera off) for as long as the SDK's slot rule holds their place, so the plan keeps
//! a place for a voice exactly while the rule keeps the voice in it.
//!
//! Owns the counting and the contenders; the plan is `call_scene`'s, the placing `call_places`'.

use std::time::Instant;

use papo_sdk::VideoKind;
use papo_sdk_ui::{Contender, SlotKind, Talkers, VoiceHold, voice_hold};

use crate::call::shown::Person;
use crate::call_scene::Counts;
use crate::call_spotlight::TileKey;

/// `people` counted for the plan, `received` videos received at once, and when a voice's place
/// runs out (to count again then). Voices are counted by `talkers` at `now`; without them,
/// only videos are (what a stage grows for).
pub(crate) fn counts(
    people: &[Person],
    received: usize,
    voices: Option<(&Talkers, Instant)>,
) -> (Counts, Option<Instant>) {
    let count =
        |each: &dyn Fn(&Person) -> bool| people.iter().filter(|person| each(person)).count();
    let others_shares = count(&|person| !person.you && person.sharing);
    let others_cameras = count(&|person| !person.you && person.camera);
    let received_shares = others_shares.min(received);
    let received_cameras = others_cameras.min(received - received_shares);
    let your_camera = count(&|person| person.you && person.camera);
    let your_share = count(&|person| person.you && person.sharing);
    let holds: Vec<VoiceHold> = match voices {
        Some((talkers, now)) => people
            .iter()
            .filter(|person| !person.camera)
            .map(|person| voice_hold(talkers, person.user, now))
            .collect(),
        None => Vec::new(),
    };
    let voices = holds
        .iter()
        .filter(|hold| **hold != VoiceHold::Gone)
        .count();
    let voice_due = holds
        .iter()
        .filter_map(|hold| match hold {
            VoiceHold::Until(until) => Some(*until),
            VoiceHold::Talking | VoiceHold::Gone => None,
        })
        .min();
    let counts = Counts {
        everyone: people.len() + others_shares + your_share,
        earners: received_shares + received_cameras + your_camera + your_share + voices,
        quiet: people.len() - received_cameras - your_camera - voices,
        cameras: others_cameras,
        share: others_shares + your_share > 0,
        capped: others_shares + others_cameras > received,
    };
    (counts, voice_due)
}

/// Whether `tile` earns a tile of its own at `now`: a camera or a share on, or a voice whose
/// place holds.
pub(super) fn earns(tile: TileKey, people: &[Person], talkers: &Talkers, now: Instant) -> bool {
    people.iter().any(|person| {
        person.user == tile.user
            && match tile.kind {
                VideoKind::Screen => person.sharing,
                VideoKind::Camera => {
                    person.camera || voice_hold(talkers, person.user, now) != VoiceHold::Gone
                }
            }
    })
}

/// Everyone's tiles, people in the order they arrived, each share after its person's tile.
pub(super) fn everyone_in_order(people: &[Person], talkers: &Talkers) -> Vec<TileKey> {
    let mut ordered: Vec<&Person> = people.iter().collect();
    ordered.sort_by_cached_key(|person| talkers.arrival(person.user).unwrap_or(usize::MAX));
    ordered
        .into_iter()
        .flat_map(|person| {
            let share = person.sharing.then(|| TileKey::screen(person.user));
            std::iter::once(TileKey::camera(person.user)).chain(share)
        })
        .collect()
}

/// The videos that contend for a tile: shares, then cameras on.
pub(super) fn video_contenders(people: &[Person]) -> impl Iterator<Item = Contender<TileKey>> + '_ {
    people.iter().flat_map(|person| {
        let share = person.sharing.then(|| Contender {
            key: TileKey::screen(person.user),
            user: person.user,
            kind: SlotKind::Share,
            yours: person.you,
        });
        let camera = person.camera.then(|| Contender {
            key: TileKey::camera(person.user),
            user: person.user,
            kind: SlotKind::Camera,
            yours: person.you,
        });
        share.into_iter().chain(camera)
    })
}

/// The voices that contend for a tile: everyone with the camera off.
pub(super) fn voice_contenders(people: &[Person]) -> impl Iterator<Item = Contender<TileKey>> + '_ {
    people
        .iter()
        .filter(|person| !person.camera)
        .map(|person| Contender {
            key: TileKey::camera(person.user),
            user: person.user,
            kind: SlotKind::Voice,
            yours: person.you,
        })
}

/// Whether `tile` is a video the call receives: someone else's camera or share, on.
pub(crate) fn received(tile: TileKey, people: &[Person]) -> bool {
    people.iter().any(|person| {
        person.user == tile.user
            && !person.you
            && match tile.kind {
                VideoKind::Screen => person.sharing,
                VideoKind::Camera => person.camera,
            }
    })
}
