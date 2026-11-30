//! Where Papo's own playback (message audio and video) is heard while a call is open: through
//! the call, so the call's echo canceller cancels it too, or on the player's own device. The
//! players stay the client's (their pipelines, controls, volume and lifetimes); this module only
//! hands them the sink that takes their sound into the call (`call_input.rs`) and tells them
//! when that changes.
//!
//! A call offers itself only when it has an echo reference (without one, sending the sound
//! through the call would only delay it), and only once its latency is known, since a sink
//! takes sound that far ahead. When calls overlap (a drain that missed its deadline), the newest
//! is the one offered. A stopping call takes no more sound and silences its output before it
//! tells the players, so nothing it holds is heard again on their own devices.

use crate::call_input::{CallInputs, REFUSED, handoff_sink};
use gstreamer as gst;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Where a player's sound goes: compared with [`LocalPlayback::route`] to know when to move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaybackRoute {
    /// The call taking the sound, by registration; `None` for the player's own device.
    call: Option<u64>,
}

impl PlaybackRoute {
    /// The player's own audio device.
    pub const OWN_DEVICE: Self = Self { call: None };

    /// Whether the sound goes through a call.
    #[must_use]
    pub fn through_call(self) -> bool {
        self.call.is_some()
    }
}

/// Shared between the media factory, which opens calls, and the client's players. Cheap to
/// clone; every clone sees the same calls.
#[derive(Clone, Default)]
pub struct LocalPlayback {
    hub: Arc<Mutex<Hub>>,
}

#[derive(Default)]
struct Hub {
    /// The call players' sound goes through, by registration.
    call: Option<(u64, Arc<CallInputs>)>,
    next_call: u64,
    watchers: Vec<(u64, Arc<dyn Fn() + Send + Sync>)>,
    next_watcher: u64,
}

impl LocalPlayback {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Where a player's sound should go now.
    #[must_use]
    pub fn route(&self) -> PlaybackRoute {
        PlaybackRoute {
            call: self.lock().call.as_ref().map(|(id, _)| *id),
        }
    }

    /// The sink that takes a player's sound into the open call, and the route it stands for; `None`
    /// when no call takes it, and the player then uses its own device. Raw audio of any format
    /// goes in; the sink plays it in time with the player's clock, which must be the system clock,
    /// as the call's is.
    ///
    /// The sink adds the call's latency to the player's, so the player's video waits for it: its
    /// sound is heard as its frames show. A paused player's sink stops taking sound and the call
    /// plays on; the sound already handed over plays out, a call latency's worth, and resuming
    /// continues after it. When the call ends, the sink takes no more sound: the player moves to
    /// its own device when told (see [`LocalPlayback::watch`]). If the call can't take the
    /// sound, the sink posts one element message on the player's bus ([`call_sink_refused`]):
    /// the player should take its sound back to its own device, and not offer it to that call
    /// again.
    #[must_use]
    pub fn call_sink(&self) -> Option<(PlaybackRoute, gst::Element)> {
        let (id, inputs) = self.lock().call.clone()?;
        // A call that is stopping takes no new player, though it is still the route for those
        // it has until it stops.
        if !inputs.is_open() {
            return None;
        }
        let sink = handoff_sink(inputs).ok()?;
        Some((PlaybackRoute { call: Some(id) }, sink))
    }

    /// Calls `changed` whenever [`LocalPlayback::route`] changes (a call opens or ends), on the
    /// thread that changed it, never under a lock of this handle's. Until the returned watch is
    /// dropped.
    #[must_use]
    pub fn watch(&self, changed: impl Fn() + Send + Sync + 'static) -> PlaybackWatch {
        let mut hub = self.lock();
        let id = hub.next_watcher;
        hub.next_watcher += 1;
        hub.watchers.push((id, Arc::new(changed)));
        PlaybackWatch {
            hub: Arc::clone(&self.hub),
            id,
        }
    }

    /// Offers `inputs` to players until the registration is dropped.
    fn open(&self, inputs: Arc<CallInputs>) -> CallRegistration {
        let id = {
            let mut hub = self.lock();
            let id = hub.next_call;
            hub.next_call += 1;
            hub.call = Some((id, inputs));
            id
        };
        notify(&self.hub);
        CallRegistration {
            hub: Arc::clone(&self.hub),
            id,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Hub> {
        lock(&self.hub)
    }
}

fn lock(hub: &Mutex<Hub>) -> MutexGuard<'_, Hub> {
    hub.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Tells every watcher, outside the lock: a watcher reads the route again.
fn notify(hub: &Mutex<Hub>) {
    let watchers: Vec<_> = lock(hub)
        .watchers
        .iter()
        .map(|(_, changed)| Arc::clone(changed))
        .collect();
    for changed in watchers {
        changed();
    }
}

/// Whether `message` is a call sink's word that its call couldn't take the player's sound. Its
/// source is the sink's own element, inside the one [`LocalPlayback::call_sink`] made.
#[must_use]
pub fn call_sink_refused(message: &gst::Message) -> bool {
    matches!(message.view(), gst::MessageView::Element(element)
        if element.structure().is_some_and(|fields| fields.name() == REFUSED))
}

/// Stops calling a [`LocalPlayback::watch`] callback when dropped.
pub struct PlaybackWatch {
    hub: Arc<Mutex<Hub>>,
    id: u64,
}

impl Drop for PlaybackWatch {
    fn drop(&mut self) {
        lock(&self.hub).watchers.retain(|(id, _)| *id != self.id);
    }
}

/// A call offered to players. Dropping it withdraws the call, if it is still the one offered,
/// and tells the players.
struct CallRegistration {
    hub: Arc<Mutex<Hub>>,
    id: u64,
}

impl Drop for CallRegistration {
    fn drop(&mut self) {
        let withdrawn = {
            let mut hub = lock(&self.hub);
            let current = hub.call.as_ref().is_some_and(|(id, _)| *id == self.id);
            if current {
                hub.call = None;
            }
            current
        };
        if withdrawn {
            notify(&self.hub);
        }
    }
}

/// One call's side of the offer, held by its engine.
pub(crate) struct CallOffer {
    local: LocalPlayback,
    /// The players' inputs on the call's output; none without an echo reference.
    inputs: Option<Arc<CallInputs>>,
    registration: Option<CallRegistration>,
}

impl CallOffer {
    pub fn new(local: &LocalPlayback, inputs: Option<Arc<CallInputs>>) -> Self {
        Self {
            local: local.clone(),
            inputs,
            registration: None,
        }
    }

    /// The call's latency is now `latency`: the sinks take sound that far ahead, and the call
    /// is offered from the first time it is known.
    pub fn latency(&mut self, latency: gst::ClockTime) {
        let Some(inputs) = &self.inputs else {
            return;
        };
        inputs.set_latency(latency);
        if self.registration.is_none() {
            self.registration = Some(self.local.open(Arc::clone(inputs)));
        }
    }

    /// The call is stopping: it takes no more sound.
    pub fn close(&mut self) {
        if let Some(inputs) = self.inputs.take() {
            inputs.close();
        }
    }

    /// The call's output is silent: players are told to move.
    pub fn withdraw(&mut self) {
        self.close();
        self.registration = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gst::prelude::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn inputs() -> Arc<CallInputs> {
        gst::init().unwrap();
        let graph = gst::Pipeline::new();
        let mixer = gst::ElementFactory::make("audiomixer").build().unwrap();
        graph.add(&mixer).unwrap();
        CallInputs::new(&graph, &mixer)
    }

    fn counted(local: &LocalPlayback) -> (Arc<AtomicUsize>, PlaybackWatch) {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        let watch = local.watch(move || {
            seen.fetch_add(1, Ordering::Relaxed);
        });
        (count, watch)
    }

    #[test]
    fn without_a_call_players_keep_their_own_device() {
        let local = LocalPlayback::new();
        assert_eq!(local.route(), PlaybackRoute::OWN_DEVICE);
        assert!(local.call_sink().is_none());
    }

    #[test]
    fn players_follow_the_newest_call_and_hear_when_it_ends() {
        let local = LocalPlayback::new();
        let (changes, _watch) = counted(&local);
        let first = local.open(inputs());
        let through_first = local.route();
        assert!(through_first.through_call());
        let (route, _sink) = local.call_sink().unwrap();
        assert_eq!(route, through_first);
        // A call whose drain missed its deadline overlaps the next one: the newest takes over,
        // and the old one's end changes nothing.
        let second = local.open(inputs());
        assert_ne!(local.route(), through_first);
        drop(first);
        assert!(local.route().through_call());
        assert_eq!(changes.load(Ordering::Relaxed), 2);
        drop(second);
        assert_eq!(local.route(), PlaybackRoute::OWN_DEVICE);
        assert_eq!(changes.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn a_call_is_offered_once_its_latency_is_known_and_only_with_inputs() {
        let local = LocalPlayback::new();
        let mut without = CallOffer::new(&local, None);
        without.latency(gst::ClockTime::from_mseconds(40));
        assert_eq!(local.route(), PlaybackRoute::OWN_DEVICE);
        let mut offer = CallOffer::new(&local, Some(inputs()));
        assert_eq!(local.route(), PlaybackRoute::OWN_DEVICE);
        offer.latency(gst::ClockTime::from_mseconds(40));
        let offered = local.route();
        assert!(offered.through_call());
        offer.latency(gst::ClockTime::from_mseconds(130));
        assert_eq!(local.route(), offered, "one offer per call");
        offer.close();
        assert_eq!(local.route(), offered, "told only once silent");
        assert!(local.call_sink().is_none(), "no new player while it stops");
        offer.withdraw();
        assert_eq!(local.route(), PlaybackRoute::OWN_DEVICE);
    }

    #[test]
    fn a_dropped_watch_hears_nothing_more() {
        let local = LocalPlayback::new();
        let (changes, watch) = counted(&local);
        drop(watch);
        drop(local.open(inputs()));
        assert_eq!(changes.load(Ordering::Relaxed), 0);
    }
}
