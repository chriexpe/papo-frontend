//! Pre-request admission for the top document of one WPE view. Subframe documents and
//! subresources retain their normal provider behavior. The SDK decides which exact URLs
//! belong to the player. WebKit enforces those decisions across ordinary loads and redirects.
#![expect(
    unsafe_code,
    reason = "WebKit filter store and retained navigation decisions"
)]

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::{Rc, Weak};

use glib_sys::{GError, gpointer};
use gobject_sys::GObject;

use super::glib::{c_string, take_error};
use super::library::{Object, Wpe};

const FILTER_ID: &std::ffi::CStr = c"player";

/// One private filter store per page. A completion never dereferences a closed page.
pub(super) struct Filter {
    wpe: &'static Wpe,
    view: Object,
    store: Object,
    directory: Rc<tempfile::TempDir>,
    installed: RefCell<Option<String>>,
    compiling: Cell<bool>,
    next: RefCell<Option<Request>>,
}

impl Filter {
    pub(super) fn new(wpe: &'static Wpe, view: Object) -> Result<Rc<Self>, String> {
        let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
        let path = c_string(&directory.path().to_string_lossy());
        // SAFETY: WebKit copies the private directory name and returns a new store.
        let store = unsafe { (wpe.webkit_user_content_filter_store_new)(path.as_ptr()) };
        if store.is_null() {
            return Err("WebKit could not create its document filter store".into());
        }
        Ok(Rc::new(Self {
            wpe,
            view,
            store,
            directory: Rc::new(directory),
            installed: RefCell::new(None),
            compiling: Cell::new(false),
            next: RefCell::new(None),
        }))
    }

    pub(super) fn armed(&self) -> bool {
        self.installed.borrow().is_some()
    }

    pub(super) fn permits(&self, address: &str) -> bool {
        self.installed.borrow().as_deref() == Some(network_address(address))
    }

    pub(super) fn admit(self: &Rc<Self>, address: &str, decision: Object) {
        // SAFETY: the decision is borrowed from the current policy callback.
        unsafe { gobject_sys::g_object_ref(decision.cast()) };
        let request = Request {
            wpe: self.wpe,
            address: network_address(address).to_owned(),
            decision,
        };
        if self.compiling.replace(true) {
            self.next.replace(Some(request));
            return;
        }
        self.compile(request);
    }

    fn compile(self: &Rc<Self>, request: Request) {
        let rules = rules(&request.address);
        IN_FLIGHT.set(IN_FLIGHT.get() + 1);
        // SAFETY: the callback owns its Pending and releases the decision on every path.
        unsafe {
            let source = glib_sys::g_bytes_new(rules.as_ptr().cast(), rules.len());
            let pending = Box::new(Pending {
                owner: Rc::downgrade(self),
                _directory: Rc::clone(&self.directory),
                request,
            });
            (self.wpe.webkit_user_content_filter_store_save)(
                self.store,
                FILTER_ID.as_ptr(),
                source,
                std::ptr::null_mut(),
                compiled,
                Box::into_raw(pending).cast(),
            );
            glib_sys::g_bytes_unref(source);
        }
    }
}

impl Drop for Filter {
    fn drop(&mut self) {
        // SAFETY: the store reference belongs to this page.
        unsafe { gobject_sys::g_object_unref(self.store.cast()) };
    }
}

struct Request {
    wpe: &'static Wpe,
    address: String,
    decision: Object,
}

impl Drop for Request {
    fn drop(&mut self) {
        if !self.decision.is_null() {
            // SAFETY: this request owns the still unanswered decision.
            unsafe {
                (self.wpe.webkit_policy_decision_ignore)(self.decision);
                gobject_sys::g_object_unref(self.decision.cast());
            }
        }
    }
}

struct Pending {
    owner: Weak<Filter>,
    _directory: Rc<tempfile::TempDir>,
    request: Request,
}

thread_local! {
    static IN_FLIGHT: Cell<usize> = const { Cell::new(0) };
}

/// Compilations retain WebKit decisions and temporary directories until their GLib callback.
pub(super) fn drain(context: &super::glib::Context) {
    while IN_FLIGHT.get() != 0 {
        // SAFETY: the runtime has closed its pages and this thread owns the live context.
        unsafe { glib_sys::g_main_context_iteration(context.raw(), glib_sys::GTRUE) };
    }
}

fn network_address(address: &str) -> &str {
    address
        .split_once('#')
        .map_or(address, |(network, _)| network)
}

fn rules(address: &str) -> String {
    // URL filters are case-insensitive unless specified. Compile an anchored literal, so
    // URL syntax (in particular '.' and '?') cannot widen the SDK's decision.
    let mut literal = String::from("^");
    for ch in address.chars() {
        if r"\.^$|?*+()[]{}".contains(ch) {
            literal.push('\\');
        }
        literal.push(ch);
    }
    literal.push('$');
    serde_json::json!([
        {"trigger": {"url-filter": ".*", "resource-type": ["top-document"]}, "action": {"type": "block"}},
        {"trigger": {"url-filter": literal, "url-filter-is-case-sensitive": true, "resource-type": ["top-document"]}, "action": {"type": "ignore-previous-rules"}}
    ]).to_string()
}

unsafe extern "C" fn compiled(store: *mut GObject, result: *mut c_void, data: gpointer) {
    // SAFETY: this is the callback for exactly one Pending allocated by admit().
    let mut pending = unsafe { Box::from_raw(data.cast::<Pending>()) };
    let wpe = pending.request.wpe;
    let mut error: *mut GError = std::ptr::null_mut();
    // SAFETY: result belongs to store, and the decision and filter are released once below.
    unsafe {
        let filter = (wpe.webkit_user_content_filter_store_save_finish)(
            store.cast(),
            result,
            &raw mut error,
        );
        let failed = !take_error(error).is_empty();
        if failed {
            log::warn!("WebKit could not compile the player document policy");
        }
        if let Some(owner) = pending.owner.upgrade() {
            let next = owner.next.take();
            if let Some(next) = next {
                owner.compile(next);
            } else {
                owner.compiling.set(false);
                if !failed && !filter.is_null() {
                    let manager = (wpe.webkit_web_view_get_user_content_manager)(owner.view);
                    (wpe.webkit_user_content_manager_remove_filter_by_id)(
                        manager,
                        FILTER_ID.as_ptr(),
                    );
                    (wpe.webkit_user_content_manager_add_filter)(manager, filter);
                    owner
                        .installed
                        .replace(Some(std::mem::take(&mut pending.request.address)));
                    let decision =
                        std::mem::replace(&mut pending.request.decision, std::ptr::null_mut());
                    (wpe.webkit_policy_decision_use)(decision);
                    gobject_sys::g_object_unref(decision.cast());
                }
            }
        }
        if !filter.is_null() {
            (wpe.webkit_user_content_filter_unref)(filter);
        }
        IN_FLIGHT.set(IN_FLIGHT.get() - 1);
    }
}
