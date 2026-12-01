//! The call's estimate of what its uplink carries: `rtpgccbwe` (Google congestion control, from
//! gst-plugins-rs' `rsrtp` plugin), placed on the connection through webrtcbin's
//! `request-aux-sender` and fed by the server's TWCC feedback (`transport_cc.rs`). It also paces
//! what leaves, holding at most 30 ms of data and never dropping. What the estimate is spent on is
//! `send_rate.rs`'s; acting on it is the engine's.
//!
//! The plugin is a soft dependency: without it the call sends at fixed rates and says so
//! (`BandwidthAdaptation::Unavailable`), never claiming to adapt.
//!
//! `rtpgccbwe` announces each new estimate from a streaming thread, often. The newest is kept
//! here and the engine woken once until it reads it, so a burst never fills the engine's queue.
//! The hookup follows webrtcsink (gst-plugins-rs 0.15.4, `webrtcsink/imp.rs`), reimplemented.

use gst::{glib, prelude::*};
use gstreamer as gst;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering},
};

/// Where the estimate starts, in bits per second, before any feedback: the camera's middle rung
/// plus voice, so a camera turned on at once neither floods a slow link nor starts blurred.
pub(crate) const START_BPS: u32 = 1_000_000;
/// The lowest estimate kept, below voice plus the camera's floor, so a starved link reads as one.
const MIN_BPS: u32 = 50_000;
/// The highest estimate worth making: the camera's top rung plus voice and overhead.
const MAX_BPS: u32 = 3_500_000;

pub(crate) struct BandwidthEstimate {
    shared: Arc<Shared>,
    available: bool,
    /// The estimate last logged, in bits per second.
    logged_bps: Option<u32>,
}

#[derive(Default)]
struct Shared {
    latest_bps: AtomicU32,
    /// A wake is waiting for the engine: later estimates only replace the value.
    queued: AtomicBool,
}

impl BandwidthEstimate {
    /// Places an estimator on `peer`'s connection when webrtcbin asks for one, and calls `wake`
    /// (on a streaming thread) when a new estimate waits. Before `peer`'s first line: the request
    /// comes when its transport is made. Without `rtpgccbwe` here, nothing is placed.
    pub fn attach(peer: &gst::Element, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let available = gst::ElementFactory::find("rtpgccbwe").is_some();
        let shared = Arc::new(Shared::default());
        if available {
            let notified = Arc::clone(&shared);
            let wake = Arc::new(wake);
            peer.connect_closure(
                "request-aux-sender",
                false,
                glib::closure!(move |_peer: &gst::Element, _transport: &gst::Object| {
                    let estimator = gst::ElementFactory::make("rtpgccbwe")
                        .property("min-bitrate", MIN_BPS)
                        .property("estimated-bitrate", START_BPS)
                        .property("max-bitrate", MAX_BPS)
                        .build()
                        .ok()?;
                    let notified = Arc::clone(&notified);
                    let wake = Arc::clone(&wake);
                    estimator.connect_notify(Some("estimated-bitrate"), move |estimator, _| {
                        let bps = estimator.property::<u32>("estimated-bitrate");
                        notified.latest_bps.store(bps, Ordering::Release);
                        if !notified.queued.swap(true, Ordering::AcqRel) {
                            wake();
                        }
                    });
                    Some(estimator)
                }),
            );
        }
        Self {
            shared,
            available,
            logged_bps: None,
        }
    }

    /// Whether this host has the estimator: not yet whether it works (that takes feedback).
    pub fn available(&self) -> bool {
        self.available
    }

    /// Whether `bps` moved more than a tenth from the estimate last logged (it changes up to
    /// ten times a second); if so, it is the one logged from now on.
    pub fn worth_logging(&mut self, bps: u32) -> bool {
        let moved = self
            .logged_bps
            .is_none_or(|logged| logged.abs_diff(bps) > logged / 10);
        if moved {
            self.logged_bps = Some(bps);
        }
        moved
    }

    /// The newest estimate, in bits per second, once one was made; clears the waiting wake
    /// first, so an estimate made while reading wakes the engine again.
    pub fn take(&self) -> Option<u32> {
        self.shared.queued.store(false, Ordering::Release);
        match self.shared.latest_bps.load(Ordering::Acquire) {
            0 => None,
            bps => Some(bps),
        }
    }
}
