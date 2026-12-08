//! Off-thread storage inventory and one native HTTP-cache clear at a time. The WPE thread
//! rechecks page ownership immediately before each clear and resumes waiting opens afterwards.

use std::{
    collections::{HashMap, HashSet},
    io,
    path::PathBuf,
    sync::mpsc::{SyncSender, sync_channel},
    thread::JoinHandle,
};

use super::{Context, PageId, PageSpec, RUNTIME, Runtime};
use crate::web_view::site_storage::{self, Inventory};

pub(super) struct Maintenance {
    sender: Option<SyncSender<()>>,
    worker: Option<JoinHandle<()>>,
    target_bytes: u64,
    busy: bool,
    again: bool,
    attempted: HashSet<String>,
    pub(super) clearing: Option<String>,
    pub(super) waiting: HashMap<PageId, (PageSpec, Option<bool>)>,
    pub(super) stopping: bool,
}

impl Maintenance {
    pub(super) fn new(root: PathBuf, context: Context, target_bytes: u64) -> Self {
        let (sender, scans) = sync_channel(1);
        let worker = std::thread::Builder::new()
            .name("papo-site-storage".into())
            .spawn(move || {
                while scans.recv().is_ok() {
                    let measured = site_storage::measure(&root);
                    context.invoke(move || {
                        RUNTIME.with_borrow_mut(|state| {
                            if let Some(runtime) = state {
                                runtime.scanned(measured);
                            }
                        });
                    });
                }
            })
            .inspect_err(|e| log::warn!("provider storage worker unavailable: {e}"))
            .ok();
        Self {
            sender: Some(sender),
            worker,
            target_bytes,
            busy: false,
            again: false,
            attempted: HashSet::new(),
            clearing: None,
            waiting: HashMap::new(),
            stopping: false,
        }
    }

    fn scan(&self) -> bool {
        self.worker.is_some()
            && self
                .sender
                .as_ref()
                .is_some_and(|sender| sender.try_send(()).is_ok())
    }
}

impl Drop for Maintenance {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Runtime {
    pub(super) fn request_trim(&mut self) {
        if self.storage.busy {
            self.storage.again = true;
        } else {
            self.storage.attempted.clear();
            self.storage.busy = self.storage.scan();
            if !self.storage.busy && self.storage.stopping {
                self.finish_stop();
            }
        }
    }

    fn scanned(&mut self, measured: io::Result<Inventory>) {
        if let Ok(inventory) = measured {
            if let Some(site) = inventory.candidate(self.storage.target_bytes, |site| {
                !self.storage.attempted.contains(site)
                    && !self.pages.values().any(|(_, active)| active == site)
            }) {
                self.storage.attempted.insert(site.to_owned());
                if self.sites.trim_cache(site) {
                    self.storage.clearing = Some(site.to_owned());
                    return;
                }
                if self.storage.scan() {
                    return;
                }
            }
            (self.events)(super::WebEvent::Storage(inventory.usage));
        } else {
            log::warn!("provider storage could not be measured");
        }
        self.storage.busy = false;
        if std::mem::take(&mut self.storage.again) {
            self.request_trim();
        } else if self.storage.stopping {
            self.finish_stop();
        }
    }

    fn cache_cleared(&mut self) {
        self.storage.clearing = None;
        for (id, (spec, focus)) in std::mem::take(&mut self.storage.waiting) {
            self.open(id, spec);
            if let Some(focus) = focus {
                self.call(id, super::PageCall::Focus(focus));
            }
        }
        if !self.storage.scan() {
            self.storage.busy = false;
            if self.storage.stopping {
                self.finish_stop();
            }
        }
    }
}

/// Called by WebKit on the WPE context, after its asynchronous cache clear finishes.
pub(in super::super) fn cache_cleared() {
    RUNTIME.with_borrow_mut(|state| {
        if let Some(runtime) = state {
            runtime.cache_cleared();
        }
    });
}
