//! Native capture fixture shared by engine-level tests and the real SDK lease-switch test.

use super::PATIENCE;
use super::{MediaDevices, synthetic_camera};
use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::CameraFacing;
use std::{
    collections::VecDeque,
    fs::OpenOptions,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
    process::Command,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// One 64x64 I420 frame (6,144 bytes — fits inside a single Linux pipe buffer so releasing the
/// FIFO latch never blocks even if the reader tears down immediately).
const I420_64X64_FRAME_BYTES: usize = 64 * 64 * 3 / 2;

static FIFO_SEQ: AtomicU64 = AtomicU64::new(0);

/// A GStreamer source bin (`filesrc location=<fifo> ! rawvideoparse ...`) that transitions
/// `NULL -> READY` immediately and blocks synchronously inside `READY -> PAUSED` on `open(fifo)`
/// until [`BlockingSource::release_latch`] opens the FIFO for writing.
pub(super) struct BlockingSource {
    fifo_path: PathBuf,
    pub(super) filesrc: gst::Element,
    released_latch: bool,
}

impl BlockingSource {
    pub(super) fn new() -> (Self, gst::Element) {
        super::init_gstreamer().expect("GStreamer available");
        let id = FIFO_SEQ.fetch_add(1, Ordering::Relaxed);
        let fifo_path = std::env::temp_dir().join(format!(
            "papo-ready-to-paused-latch-{}-{id}.fifo",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&fifo_path);
        let status = Command::new("mkfifo")
            .arg(&fifo_path)
            .status()
            .expect("mkfifo available");
        assert!(
            status.success(),
            "mkfifo failed for {}",
            fifo_path.display()
        );

        let bin = gst::parse::bin_from_description(
            &format!(
                "filesrc name=blocker location={} ! queue ! \
                 rawvideoparse format=i420 width=64 height=64 framerate=30/1",
                fifo_path.display()
            ),
            true,
        )
        .expect("blocking filesrc bin");
        let filesrc = bin.by_name("blocker").expect("blocker filesrc");
        let handle = Self {
            fifo_path,
            filesrc,
            released_latch: false,
        };
        (handle, bin.upcast())
    }

    /// Waits until `filesrc` has reached `READY` and settled into blocking inside `READY -> PAUSED`.
    pub(super) async fn wait_blocked_in_ready_to_paused(&self) {
        let deadline = Instant::now() + PATIENCE;
        while self.filesrc.current_state() != gst::State::Ready {
            assert!(
                Instant::now() < deadline,
                "source never reached READY (current={:?})",
                self.filesrc.current_state()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // Let the worker enter `filesrc`'s `READY -> PAUSED` `open(fifo)` call and confirm it
        // stays held in `READY` rather than advancing to `PAUSED` or `PLAYING`.
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(
            self.filesrc.current_state(),
            gst::State::Ready,
            "source did not stay blocked in READY -> PAUSED"
        );
    }

    /// Unblocks `open(fifo)` and writes one valid I420 frame so a non-canceled open would succeed
    /// and produce video frames. Asserts via `O_WRONLY | O_NONBLOCK` that `filesrc` was actually
    /// blocked inside `open(fifo, O_RDONLY)` (`READY -> PAUSED`) when called.
    pub(super) fn release_latch(&mut self, write_frame: bool) {
        self.release_latch_inner(true, write_frame);
    }

    fn release_latch_inner(&mut self, require_reader: bool, write_frame: bool) {
        if self.released_latch {
            return;
        }
        self.released_latch = true;
        // `O_NONBLOCK` on Linux (`0o4000`): succeeds only if `filesrc` is actively blocked in
        // `open(O_RDONLY)`, and returns `ENXIO` otherwise without hanging.
        const O_NONBLOCK: i32 = 0o4000;
        let opened = OpenOptions::new()
            .write(true)
            .custom_flags(O_NONBLOCK)
            .open(&self.fifo_path);
        match opened {
            Ok(mut writer) => {
                if write_frame {
                    let frame = vec![0u8; I420_64X64_FRAME_BYTES];
                    let _ = writer.write_all(&frame);
                    let _ = writer.flush();
                }
            }
            Err(error) if require_reader => {
                panic!(
                    "expected filesrc to be blocked in READY -> PAUSED open(fifo) at latch \
                     release, but O_WRONLY|O_NONBLOCK failed: {error}"
                );
            }
            Err(_) => {}
        }
    }

    /// Waits until `filesrc` has returned all the way to `gst::State::Null`.
    pub(super) async fn wait_null(&self) {
        let deadline = Instant::now() + PATIENCE;
        while self.filesrc.current_state() != gst::State::Null {
            assert!(
                Instant::now() < deadline,
                "canceled source did not return to Null (state={:?})",
                self.filesrc.current_state()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

impl Drop for BlockingSource {
    fn drop(&mut self) {
        self.release_latch_inner(false, false);
        let _ = std::fs::remove_file(&self.fifo_path);
    }
}

pub(super) struct TestDevices {
    cameras: Mutex<VecDeque<gst::Element>>,
}

impl TestDevices {
    pub(super) fn new(cameras: Vec<gst::Element>) -> Self {
        Self {
            cameras: Mutex::new(cameras.into()),
        }
    }
}

impl MediaDevices for TestDevices {
    fn speaker(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("fakesink")
            .property("sync", false)
            .property("async", false)
            .build()
            .ok()
    }

    fn microphone(&self) -> Option<gst::Element> {
        gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .build()
            .ok()
    }

    fn camera(&self, _facing: CameraFacing) -> Option<gst::Element> {
        self.cameras
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
            .or_else(synthetic_camera)
    }
}
