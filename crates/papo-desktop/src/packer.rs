//! The process's one thread that packs decoded video frames for Rune: message playback's
//! (`playback::frames`) and a call's (`call_video`).
//!
//! Every frame is packed here, copied once from the decoder's mapped buffer, so the allocator
//! keeps one arena for all frames: packed on each pipeline's streaming thread and freed on
//! Rune's, they left an arena per thread holding freed frames (about 150 MiB with three message
//! videos playing). A job is queued at most once at a time by its owner and packs only its
//! newest frame when its turn comes, so a packer that falls behind drops stale frames instead
//! of queueing them. What a job packs, and where it hands the frame, is the job's.

use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Work for the packer: pack the newest frame its owner holds, if any, and hand it on.
pub(crate) trait PackJob: Send + Sync + 'static {
    /// Runs on the packer's thread.
    fn pack_latest(&self);
}

/// Queues `job` on the packer thread. Its owner queues it at most once until it runs.
pub(crate) fn queue(job: Arc<dyn PackJob>) {
    let sent = packer()
        .queue
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .send(job);
    if sent.is_err() {
        log::warn!("The video frame packer stopped");
    }
}

/// The packer thread's queue.
struct Packer {
    queue: Mutex<mpsc::Sender<Arc<dyn PackJob>>>,
}

/// The process's packer, started the first time a frame comes.
fn packer() -> &'static Packer {
    static PACKER: OnceLock<Packer> = OnceLock::new();
    PACKER.get_or_init(|| {
        let (queue, inbox) = mpsc::channel::<Arc<dyn PackJob>>();
        let started = std::thread::Builder::new()
            .name("papo-packer".into())
            .spawn(move || {
                for job in inbox {
                    job.pack_latest();
                }
            });
        if started.is_err() {
            log::warn!("The video frame packer couldn't start");
        }
        Packer {
            queue: Mutex::new(queue),
        }
    })
}
