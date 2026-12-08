//! The WebView thread: its GLib main context and loop, the display, the open pages and the
//! sites' sessions. Other threads hand it work through the context (`Thread::run`); it posts
//! what happens through `Events`. Stopping closes every page, lets the sessions go and joins
//! the thread, so the app's exit fence leaves no WebKit work behind.
//!
//! Owns the thread and what lives on it. Safety: the context is made here, kept until the
//! thread has joined, and is the thread-default context of the WebView thread, where every
//! WPE and WebKit call is made.

#![expect(
    unsafe_code,
    reason = "the WebView thread's GLib main context and loop"
)]

pub(super) mod maintenance;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::thread::JoinHandle;

use glib_sys::GMainLoop;

use super::glib::Context;
use super::library::{Object, Wpe, loaded};
use super::page::{Page, Shared};
use super::sites::Sites;
use super::{Events, PageCall, PageId, PageSpec, WebEvent, classes};

/// The thread, from the other threads' side.
pub(super) struct Thread {
    context: Context,
    handle: Option<JoinHandle<()>>,
}

impl Thread {
    pub(super) fn start(
        root: PathBuf,
        render_node: Option<String>,
        events: Events,
        target_bytes: u64,
    ) -> Thread {
        let context = Context::new();
        let thread_context = context.clone();
        let failed = events.clone();
        let handle = std::thread::Builder::new()
            .name("papo-webview".into())
            .spawn(move || {
                run(
                    &thread_context,
                    root,
                    render_node.as_deref(),
                    &events,
                    target_bytes,
                );
            })
            .map_err(|error| {
                log::warn!("the WebView thread didn't start: {error}");
                failed(WebEvent::Unavailable(error.to_string()));
            })
            .ok();
        Thread { context, handle }
    }

    /// Runs `work` with the thread's state, after what was asked before it. Work for a thread
    /// that has stopped (WPE unavailable) is dropped.
    pub(super) fn run(&self, work: impl FnOnce(&mut Runtime) + Send + 'static) {
        self.context.invoke(move || {
            RUNTIME.with_borrow_mut(|runtime| {
                if let Some(runtime) = runtime {
                    work(runtime);
                }
            });
        });
    }
}

impl Drop for Thread {
    fn drop(&mut self) {
        self.run(Runtime::stop);
        if let Some(handle) = self.handle.take()
            && handle.join().is_err()
        {
            log::warn!("the WebView thread panicked");
        }
    }
}

thread_local! {
    static RUNTIME: RefCell<Option<Runtime>> = const { RefCell::new(None) };
}

/// The WebView thread's state.
pub(super) struct Runtime {
    wpe: &'static Wpe,
    context: Context,
    main_loop: *mut GMainLoop,
    display: Object,
    /// Papo's WebKit context, released here when the thread stops.
    web_context: Object,
    /// Each open page, made by `Page::open` and taken back into its box only to close.
    pages: HashMap<PageId, (NonNull<Page>, String)>,
    storage: maintenance::Maintenance,
    sites: Sites,
    events: Events,
}

fn run(
    context: &Context,
    root: PathBuf,
    render_node: Option<&str>,
    events: &Events,
    target_bytes: u64,
) {
    // SAFETY: this thread takes the context as its default for every source WebKit adds.
    unsafe { glib_sys::g_main_context_push_thread_default(context.raw()) };
    match Runtime::new(context.clone(), root, render_node, events, target_bytes) {
        Ok(runtime) => {
            let main_loop = runtime.main_loop;
            RUNTIME.set(Some(runtime));
            RUNTIME.with_borrow_mut(|state| {
                if let Some(runtime) = state {
                    runtime.request_trim();
                }
            });
            events(WebEvent::Ready);
            // SAFETY: the loop made for this context; `stop` quits it.
            unsafe {
                glib_sys::g_main_loop_run(main_loop);
                glib_sys::g_main_loop_unref(main_loop);
            }
            RUNTIME.set(None);
            super::document_filter::drain(context);
        }
        Err(reason) => {
            log::info!("provider players are off: {reason}");
            events(WebEvent::Unavailable(reason));
        }
    }
    // SAFETY: undoes the push above, on the same thread.
    unsafe { glib_sys::g_main_context_pop_thread_default(context.raw()) };
}

impl Runtime {
    fn new(
        context: Context,
        root: PathBuf,
        render_node: Option<&str>,
        events: &Events,
        target_bytes: u64,
    ) -> Result<Runtime, String> {
        let wpe = loaded().map_err(|unavailable| unavailable.0)?;
        let types = classes::types(wpe).map_err(|unavailable| unavailable.0)?;
        let display =
            classes::make_display(wpe, types, render_node).map_err(|unavailable| unavailable.0)?;
        // SAFETY: a loop on this thread's context, and a WebKit context this runtime owns.
        let (main_loop, web_context) = unsafe {
            (
                glib_sys::g_main_loop_new(context.raw(), glib_sys::GFALSE),
                (wpe.webkit_web_context_new)(),
            )
        };
        Ok(Runtime {
            wpe,
            storage: maintenance::Maintenance::new(root.clone(), context.clone(), target_bytes),
            context,
            main_loop,
            display,
            web_context,
            pages: HashMap::new(),
            sites: Sites::new(wpe, root, events.clone()),
            events: events.clone(),
        })
    }

    pub(super) fn open(&mut self, id: PageId, spec: PageSpec) {
        self.close(id);
        if self.storage.stopping {
            return;
        }
        if self.storage.clearing.as_deref() == Some(&spec.site) {
            self.storage.waiting.insert(id, (spec, None));
            return;
        }
        let site = spec.site.clone();
        let session = match self.sites.session(&spec.site) {
            Ok(session) => session,
            Err(error) => {
                log::warn!("a player's site storage didn't open: {error}");
                (self.events)(WebEvent::Page(id, super::PageEvent::Failed));
                return;
            }
        };
        let shared = Shared {
            wpe: self.wpe,
            context: self.context.clone(),
            display: self.display,
            web_context: self.web_context,
        };
        match Page::open(shared, session, id, spec, self.events.clone()) {
            Ok(page) => {
                self.sites.played(&site);
                self.pages.insert(id, (page, site));
            }
            Err(error) => {
                log::warn!("a provider page didn't open: {error}");
                (self.events)(WebEvent::Page(id, super::PageEvent::Failed));
            }
        }
    }

    pub(super) fn call(&mut self, id: PageId, call: PageCall) {
        if let Some((spec, focus)) = self.storage.waiting.get_mut(&id) {
            match call {
                PageCall::Resize { size_pt, scale } => {
                    spec.size_pt = size_pt;
                    spec.scale = scale;
                }
                PageCall::Focus(focused) => *focus = Some(focused),
                PageCall::Mute(muted) => spec.muted = muted,
                // Nothing is rendered or focused until the native page opens.
                PageCall::Input(_) => {}
            }
            return;
        }
        let Some((page, _)) = self.pages.get(&id) else {
            return;
        };
        // SAFETY: an open page, alive until `close` takes it out of the map.
        let page = unsafe { page.as_ref() };
        match call {
            PageCall::Resize { size_pt, scale } => page.resize(size_pt, scale),
            PageCall::Input(input) => page.input(input),
            PageCall::Focus(focused) => page.focus(focused),
            PageCall::Mute(muted) => page.mute(muted),
        }
    }

    pub(super) fn close(&mut self, id: PageId) {
        self.storage.waiting.remove(&id);
        if let Some((page, site)) = self.pages.remove(&id) {
            // SAFETY: the page `Page::open` leaked, out of the map, taken back once.
            unsafe { Box::from_raw(page.as_ptr()) }.close();
            if !self.pages.values().any(|(_, open)| *open == site) {
                self.request_trim();
            }
        }
    }

    pub(super) fn report_site(&mut self, site: &str) {
        self.sites.report(site);
    }

    pub(super) fn clear_site(&mut self, site: &str) {
        self.sites.clear(site);
    }

    fn stop(&mut self) {
        self.storage.stopping = true;
        self.storage.waiting.clear();
        for (_, (page, _)) in self.pages.drain() {
            // SAFETY: as `close`.
            unsafe { Box::from_raw(page.as_ptr()) }.close();
        }
        self.request_trim();
    }

    fn finish_stop(&mut self) {
        self.sites.close();
        // SAFETY: the pages using the context are closed; the loop `run` is running.
        unsafe {
            gobject_sys::g_object_unref(self.web_context.cast());
            glib_sys::g_main_loop_quit(self.main_loop);
        }
    }
}
