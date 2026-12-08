//! One bounded native Surface writer per destination. Revocation wakes it; drain follows Window drop.
use crate::surface::{PostOutcome, PresentWindow, Window};
use papo_call::{CpuVideoDestination, VideoRotation};
use papo_ffi::{call_native::FfiVideoDestination, calls::FfiCall};
use papo_sdk::{VideoDestination, VideoDestinationId, VideoTarget};
use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    thread,
};
use tokio::sync::watch;

const MAX_DESTINATIONS: usize = 16;
static LIVE_DESTINATIONS: AtomicUsize = AtomicUsize::new(0);
static NEXT_DESTINATION: AtomicU64 = AtomicU64::new(1);

struct Slot;
impl Slot {
    fn acquire() -> Result<Self, &'static str> {
        LIVE_DESTINATIONS
            .try_update(Ordering::AcqRel, Ordering::Acquire, |live| {
                (live < MAX_DESTINATIONS).then_some(live + 1)
            })
            .map(|_| Self)
            .map_err(|_| "native surface capacity reached")
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        LIVE_DESTINATIONS.fetch_sub(1, Ordering::AcqRel);
    }
}
struct Wake {
    ready: Mutex<bool>,
    changed: Condvar,
}
impl Wake {
    fn wake(&self) {
        *self
            .ready
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        self.changed.notify_one();
    }
    fn wait(&self, destination: &CpuVideoDestination) {
        let mut ready = self
            .ready
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while !*ready && !destination.is_revoked() {
            ready = self
                .changed
                .wait(ready)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        *ready = false;
    }
}
struct Drained {
    signal: watch::Sender<bool>,
    _slot: Slot,
}
impl Drop for Drained {
    fn drop(&mut self) {
        self.signal.send_replace(true);
    }
}

pub(crate) fn create(
    call: &FfiCall,
    target: VideoTarget,
    window: Window,
) -> Result<Arc<FfiVideoDestination>, &'static str> {
    let slot = Slot::acquire()?;
    let raw = NEXT_DESTINATION
        .try_update(Ordering::AcqRel, Ordering::Acquire, |v| v.checked_add(1))
        .map_err(|_| "native destination identities exhausted")?;
    let native = Arc::new(CpuVideoDestination::new(
        VideoDestinationId::from_raw(raw),
        target,
    ));
    let wake = Arc::new(Wake {
        ready: Mutex::new(false),
        changed: Condvar::new(),
    });
    let notified = Arc::clone(&wake);
    native.set_waker(Some(Arc::new(move || notified.wake())));
    let (released, observer) = watch::channel(false);
    let writer = Arc::clone(&native);
    thread::Builder::new()
        .name("papo-sdk-surface".into())
        .spawn(move || {
            run_writer(
                &writer,
                &wake,
                window,
                Drained {
                    signal: released,
                    _slot: slot,
                },
            );
        })
        .map_err(|_| "native surface worker unavailable")?;
    Ok(FfiVideoDestination::for_call(
        native,
        call.native_handle(),
        observer,
    ))
}

fn run_writer<W: PresentWindow>(
    writer: &CpuVideoDestination,
    wake: &Wake,
    window: W,
    drained: Drained,
) {
    // Drop order is part of the contract: the platform window precedes the completion,
    // including unwinding. A revoke or a render failure alone never publishes drain.
    let _drained = drained;
    let mut window = window;
    while !writer.is_revoked() {
        wake.wait(writer);
        if writer.is_revoked() {
            break;
        }
        let Some(lease) = writer.take() else {
            continue;
        };
        if !lease.is_current() {
            continue;
        }
        // CPU ownership proof. Android GPU paths can consume the same native lease later.
        let Ok(pixels) = lease
            .to_frame()
            .and_then(|frame| frame.pack_bgra(VideoRotation::Upright))
        else {
            continue;
        };
        let current = || lease.is_current();
        if window.present_rgba(&pixels, &current) == PostOutcome::Failed {
            writer.revoke();
            break;
        }
    }
    writer.set_waker(None);
    drop(window);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    struct WindowDrop(Arc<AtomicBool>);
    impl PresentWindow for WindowDrop {
        fn present_rgba(&mut self, _: &papo_call::PackedBgra, _: &dyn Fn() -> bool) -> PostOutcome {
            panic!("no frame offered")
        }
    }
    impl Drop for WindowDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    #[tokio::test]
    async fn surface_completion_is_published_only_after_the_native_owner_drops() {
        let native = Arc::new(CpuVideoDestination::new(
            VideoDestinationId::from_raw(900),
            VideoTarget {
                participant: papo_sdk::Uuid::nil(),
                kind: papo_sdk::VideoKind::Camera,
            },
        ));
        let wake = Arc::new(Wake {
            ready: Mutex::new(false),
            changed: Condvar::new(),
        });
        let notified = Arc::clone(&wake);
        native.set_waker(Some(Arc::new(move || notified.wake())));
        let dropped = Arc::new(AtomicBool::new(false));
        let (signal, mut observed) = watch::channel(false);
        let drained = Drained {
            signal,
            _slot: Slot::acquire().expect("writer admission"),
        };
        let owned = Arc::clone(&native);
        let window = WindowDrop(Arc::clone(&dropped));
        let worker = thread::spawn(move || {
            run_writer(&owned, &wake, window, drained);
        });
        assert!(!*observed.borrow());
        native.revoke();
        observed
            .wait_for(|drained| *drained)
            .await
            .expect("actual release");
        assert!(dropped.load(Ordering::Acquire));
        worker.join().expect("writer joined");
    }
}
