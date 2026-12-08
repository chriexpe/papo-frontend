//! Deterministic foreign observation retirement; domain revocation remains in SDK capabilities.

use std::sync::{Arc, Weak};

use crate::subscription::PullStream;

pub(crate) trait CancelObservation: Send + Sync {
    fn cancel_observation(&self);
}

impl<T> CancelObservation for PullStream<T> {
    fn cancel_observation(&self) {
        self.close();
    }
}

/// Accessed under an owner's existing mutex, so subscribe and release are indivisible.
#[derive(Default)]
pub(crate) struct Observations(Vec<Weak<dyn CancelObservation>>);

impl Observations {
    pub(crate) fn register<T: 'static>(&mut self, stream: &Arc<PullStream<T>>) {
        self.register_owner(stream);
    }

    pub(crate) fn register_owner<T: CancelObservation + 'static>(&mut self, owner: &Arc<T>) {
        self.0.retain(|entry| entry.strong_count() > 0);
        let erased: Arc<dyn CancelObservation> = owner.clone();
        self.0.push(Arc::downgrade(&erased));
    }

    pub(crate) fn cancel(&mut self) {
        for observation in self.0.drain(..).filter_map(|entry| entry.upgrade()) {
            observation.cancel_observation();
        }
    }
}

impl Drop for Observations {
    fn drop(&mut self) {
        self.cancel();
    }
}
