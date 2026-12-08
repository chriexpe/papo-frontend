//! Synchronous platform workers which can outlive the UI loop. Their owners
//! wait at exit for a bounded time and report any outstanding OS call.

use std::{sync::mpsc, thread::JoinHandle, time::Duration};

pub(crate) struct ExitWorker {
    thread: JoinHandle<()>,
    ended: mpsc::Receiver<()>,
}

impl ExitWorker {
    pub(crate) fn start(name: &str, work: impl FnOnce() + Send + 'static) -> std::io::Result<Self> {
        let (done, ended) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                work();
                let _ = done.send(());
            })?;
        Ok(Self { thread, ended })
    }

    pub(crate) fn finish(self, deadline: Duration) {
        let name = self
            .thread
            .thread()
            .name()
            .unwrap_or("platform worker")
            .to_owned();
        if self.ended.recv_timeout(deadline) == Err(mpsc::RecvTimeoutError::Timeout) {
            log::warn!("{name} was still running at exit");
        } else if self.thread.join().is_err() {
            log::warn!("{name} panicked");
        }
    }
}
