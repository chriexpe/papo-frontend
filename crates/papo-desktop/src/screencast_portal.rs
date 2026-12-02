//! The `ScreenCast` portal (`org.freedesktop.portal.ScreenCast`, `docs/design.md` §17.2 "Share
//! screen opens the `ScreenCast` portal's own picker; Papo draws nothing before it"): a session in
//! which the person picks one screen or window in the system's own dialog, and the `PipeWire`
//! stream of only that source. Asked only on a press of Share screen. The compositor decides what
//! may be captured; Papo never names a source, never asks the portal to remember the choice
//! (each share is picked again, so it can't silently capture another), and shows the cursor as
//! the picture shows it.
//!
//! Owns the session's requests (`CreateSession`, `SelectSources`, `Start`, `OpenPipeWireRemote`)
//! and its end: closing it, and hearing that the system closed it (the person stopped sharing
//! from the desktop, or the compositor revoked it). A choice that ends without a screen (Papo no
//! longer wants it, the person declined, the portal failed or never answered) closes what it
//! has open at the portal: the request being answered, whose dialog then goes, and the session. Waiting for each answer is
//! `portal_request.rs`'s; sharing the stream with the call is the shell's (`shell/call_screen.rs`).

use std::collections::HashMap;
use std::future::Future;
use std::os::fd::OwnedFd;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use futures_util::StreamExt;
use zbus::{OwnedObjectPath, Variant, zvariant::OwnedVariant};

use crate::portal_request::{Pending, Unanswered};

/// How long each answer is waited for; long enough for a person to pick in the dialog.
const ANSWER_WAIT: Duration = Duration::from_secs(300);

/// The tokens the requests' object paths end in. One choice runs at a time (the shell's), so
/// they are reused; each session's own token is numbered, since sessions overlap while a share
/// is replaced.
const CREATE_TOKEN: &str = "papo_screen_create";
const SELECT_TOKEN: &str = "papo_screen_select";
const START_TOKEN: &str = "papo_screen_start";

/// `SelectSources` `types`: a monitor or a window, as far as the portal offers them.
const MONITOR: u32 = 1;
const WINDOW: u32 = 2;
/// `cursor_mode`s: drawn into the picture, else left out.
const CURSOR_EMBEDDED: u32 = 2;
const CURSOR_HIDDEN: u32 = 1;

#[zbus::proxy(
    interface = "org.freedesktop.portal.ScreenCast",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait ScreenCast {
    fn create_session(&self, options: HashMap<&str, Variant<'_>>) -> zbus::Result<OwnedObjectPath>;

    fn select_sources(
        &self,
        session_handle: &OwnedObjectPath,
        options: HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<OwnedObjectPath>;

    fn start(
        &self,
        session_handle: &OwnedObjectPath,
        parent_window: &str,
        options: HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<OwnedObjectPath>;

    fn open_pipe_wire_remote(
        &self,
        session_handle: &OwnedObjectPath,
        options: HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<zbus::OwnedFd>;

    #[zbus(property)]
    fn available_cursor_modes(&self) -> zbus::Result<u32>;

    #[zbus(property)]
    fn available_source_types(&self) -> zbus::Result<u32>;
}

#[zbus::proxy(
    interface = "org.freedesktop.portal.Session",
    default_service = "org.freedesktop.portal.Desktop"
)]
trait Session {
    fn close(&self) -> zbus::Result<()>;

    #[zbus(signal)]
    fn closed(&self, details: HashMap<String, OwnedVariant>) -> zbus::Result<()>;
}

/// What asking for a screen came to.
pub(crate) enum ScreenChoice {
    /// The person picked a screen or window: its stream, open.
    Chosen(Box<ScreenSession>),
    /// The person closed the dialog without picking: nothing to say.
    Cancelled,
    /// There is no `ScreenCast` portal on this desktop.
    NoPortal,
    /// The portal failed, or gave no answer in time.
    Failed,
}

impl std::fmt::Debug for ScreenChoice {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            ScreenChoice::Chosen(_) => "Chosen",
            ScreenChoice::Cancelled => "Cancelled",
            ScreenChoice::NoPortal => "NoPortal",
            ScreenChoice::Failed => "Failed",
        })
    }
}

/// A picked screen's session: the `PipeWire` remote that shows only its stream, and the stream.
/// It stays open until [`Closer::close`] or the system closes it ([`Closing::closed`]).
pub(crate) struct ScreenSession {
    pub remote: OwnedFd,
    pub node_id: u32,
    session: SessionProxy<'static>,
    closed: ClosedStream,
}

impl ScreenSession {
    /// Splits the session into what closes it and what hears the system close it.
    pub(crate) fn split(self) -> (OwnedFd, u32, Closer, Closing) {
        (
            self.remote,
            self.node_id,
            Closer(self.session),
            Closing(self.closed),
        )
    }
}

/// Closes a session; closing one the system already closed does nothing.
pub(crate) struct Closer(SessionProxy<'static>);

impl Closer {
    pub(crate) async fn close(self) {
        if let Err(error) = self.0.close().await {
            log::info!("the screen-cast session didn't close: {error}");
        }
    }
}

/// Hears the system close a session.
pub(crate) struct Closing(ClosedStream);

impl Closing {
    /// Returns once the system closed the session (or the bus went away).
    pub(crate) async fn closed(mut self) {
        let _ = self.0.next().await;
    }
}

/// Asks the `ScreenCast` portal over `connection` for a screen the person picks, until
/// `abandoned` (then `Cancelled`, the portal's dialog gone). Each call numbers its session
/// `serial`.
pub(crate) async fn choose(
    connection: &zbus::Connection,
    serial: u64,
    abandoned: impl Future<Output = ()>,
) -> ScreenChoice {
    choose_within(connection, serial, ANSWER_WAIT, abandoned).await
}

/// [`choose`], waiting `wait` for each answer.
async fn choose_within(
    connection: &zbus::Connection,
    serial: u64,
    wait: Duration,
    abandoned: impl Future<Output = ()>,
) -> ScreenChoice {
    let open = Open::default();
    let choice = tokio::select! {
        choice = steps(connection, serial, wait, &open) => choice,
        () = abandoned => ScreenChoice::Cancelled,
    };
    // Whatever didn't become the share's is let go at the portal.
    open.release(connection).await;
    choice
}

/// The choice's requests and session, in order.
async fn steps(
    connection: &zbus::Connection,
    serial: u64,
    wait: Duration,
    open: &Open,
) -> ScreenChoice {
    let Ok(portal) = ScreenCastProxy::new(connection).await else {
        return ScreenChoice::NoPortal;
    };
    // An unreadable property is a desktop without the ScreenCast portal (or without any portal).
    let cursor_modes = match portal.available_cursor_modes().await {
        Ok(modes) => modes,
        Err(error) => {
            log::info!("no ScreenCast portal: {error}");
            return ScreenChoice::NoPortal;
        }
    };
    let session = match create_session(connection, &portal, serial, wait, open).await {
        Ok(Some(session)) => session,
        Ok(None) => return ScreenChoice::Cancelled,
        Err(error) => {
            log::warn!("the ScreenCast portal made no session: {error:?}");
            return ScreenChoice::Failed;
        }
    };
    let Ok(proxy) = SessionProxy::builder(connection)
        .path(session.clone())
        .build()
        .await
    else {
        return ScreenChoice::Failed;
    };
    // Heard from here, so a close during the dialog isn't missed.
    let Ok(closed) = proxy.receive_closed().await else {
        return ScreenChoice::Failed;
    };
    // A portal that can't say offers monitors (version 1 had nothing else).
    let source_types = portal
        .available_source_types()
        .await
        .map_or(MONITOR, |offered| offered & (MONITOR | WINDOW));
    let source_types = if source_types == 0 {
        MONITOR
    } else {
        source_types
    };
    let offered = Offered {
        source_types,
        cursor_modes,
    };
    let node_id = match pick(connection, &portal, &session, offered, wait, open).await {
        Ok(Some(node_id)) => node_id,
        Ok(None) => return ScreenChoice::Cancelled,
        Err(error) => {
            log::warn!("the ScreenCast portal failed: {error:?}");
            return ScreenChoice::Failed;
        }
    };
    match portal.open_pipe_wire_remote(&session, HashMap::new()).await {
        Ok(remote) => {
            // The share's from here: its screen closes it.
            lock(&open.session).take();
            ScreenChoice::Chosen(Box::new(ScreenSession {
                remote: remote.into(),
                node_id,
                session: proxy,
                closed,
            }))
        }
        Err(error) => {
            log::warn!("the ScreenCast portal's PipeWire remote didn't open: {error}");
            ScreenChoice::Failed
        }
    }
}

/// What a choice has open at the portal: the request waiting for its answer, and the session
/// once made, until a screen takes it.
#[derive(Default)]
struct Open {
    request: Mutex<Option<OwnedObjectPath>>,
    session: Mutex<Option<OwnedObjectPath>>,
}

impl Open {
    /// A request is about to be made, where `pending` predicts: open (to close) from now.
    fn asking(&self, pending: &Pending) {
        *lock(&self.request) = pending.predicted();
    }

    /// Waits for the answer to the request the portal returned as `handle`, which stays open
    /// (to close) until it comes.
    async fn answer(
        &self,
        connection: &zbus::Connection,
        pending: Pending,
        handle: &OwnedObjectPath,
        wait: Duration,
    ) -> Result<crate::portal_request::Answer, Unanswered> {
        *lock(&self.request) = Some(handle.clone());
        let answer = pending.answer(connection, handle, wait).await;
        if answer.is_ok() {
            lock(&self.request).take();
        }
        answer
    }

    /// Closes what is still open: the request (its dialog goes) and the session.
    async fn release(&self, connection: &zbus::Connection) {
        let request = lock(&self.request).take();
        if let Some(request) = request {
            crate::portal_request::close(connection, &request).await;
        }
        let session = lock(&self.session).take();
        if let Some(session) = session {
            // Called by path: it closes even a session whose proxy couldn't be made.
            let closed = connection
                .call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    session.as_str(),
                    Some("org.freedesktop.portal.Session"),
                    "Close",
                    &(),
                )
                .await;
            if let Err(error) = closed {
                log::info!("the screen-cast session didn't close: {error}");
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `CreateSession`: the new session's handle; `None` if the person or the portal declined.
async fn create_session(
    connection: &zbus::Connection,
    portal: &ScreenCastProxy<'_>,
    serial: u64,
    wait: Duration,
    open: &Open,
) -> Result<Option<OwnedObjectPath>, Unanswered> {
    let pending = Pending::subscribe(connection, CREATE_TOKEN).await?;
    let session_token = format!("papo_screen_{serial}");
    let options = HashMap::from([
        ("handle_token", Variant::from(pending.token())),
        (
            "session_handle_token",
            Variant::from(session_token.as_str()),
        ),
    ]);
    // The session can exist before its answer comes (or if it never does): where the portal
    // puts it is known, so it is closed with the rest if the choice ends there.
    let sender = connection
        .unique_name()
        .map(|name| name.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let predicted = format!("/org/freedesktop/portal/desktop/session/{sender}/{session_token}");
    *lock(&open.session) = OwnedObjectPath::try_from(predicted).ok();
    open.asking(&pending);
    let handle = portal.create_session(options).await?;
    let answer = open.answer(connection, pending, &handle, wait).await?;
    if !granted(answer.response)? {
        return Ok(None);
    }
    // A string in the specification; some portals have sent an object path.
    let session = answer
        .results
        .get("session_handle")
        .and_then(|value| {
            String::try_from(value.clone())
                .ok()
                .and_then(|path| OwnedObjectPath::try_from(path).ok())
                .or_else(|| OwnedObjectPath::try_from(value.clone()).ok())
        })
        .ok_or(Unanswered::Silent)?;
    *lock(&open.session) = Some(session.clone());
    Ok(Some(session))
}

/// `SelectSources` then `Start`: the picked stream's node; `None` if the person cancelled.
async fn pick(
    connection: &zbus::Connection,
    portal: &ScreenCastProxy<'_>,
    session: &OwnedObjectPath,
    offered: Offered,
    wait: Duration,
    open: &Open,
) -> Result<Option<u32>, Unanswered> {
    let cursor_modes = offered.cursor_modes;
    let cursor = if cursor_modes & CURSOR_EMBEDDED != 0 {
        CURSOR_EMBEDDED
    } else {
        CURSOR_HIDDEN
    };
    let pending = Pending::subscribe(connection, SELECT_TOKEN).await?;
    let mut options = HashMap::from([
        ("handle_token", Variant::from(pending.token())),
        ("types", Variant::from(offered.source_types)),
        ("multiple", Variant::from(false)),
    ]);
    if cursor_modes & cursor != 0 {
        options.insert("cursor_mode", Variant::from(cursor));
    }
    open.asking(&pending);
    let handle = portal.select_sources(session, options).await?;
    let answer = open.answer(connection, pending, &handle, wait).await?;
    if !granted(answer.response)? {
        return Ok(None);
    }

    let pending = Pending::subscribe(connection, START_TOKEN).await?;
    let options = HashMap::from([("handle_token", Variant::from(pending.token()))]);
    // No parent window: the dialog stands on its own (Rune doesn't export its surface).
    open.asking(&pending);
    let handle = portal.start(session, "", options).await?;
    let answer = open.answer(connection, pending, &handle, wait).await?;
    if !granted(answer.response)? {
        return Ok(None);
    }
    let node_id = answer
        .results
        .get("streams")
        .and_then(|value| <Vec<(u32, HashMap<String, OwnedVariant>)>>::try_from(value.clone()).ok())
        .and_then(|streams| streams.first().map(|(node_id, _)| *node_id))
        .ok_or(Unanswered::Silent)?;
    Ok(Some(node_id))
}

/// What the portal offers to share, and how it can show the cursor (bit sets).
#[derive(Clone, Copy)]
struct Offered {
    source_types: u32,
    cursor_modes: u32,
}

/// A Response: `Ok(true)` granted, `Ok(false)` the person cancelled, an error otherwise.
fn granted(response: u32) -> Result<bool, Unanswered> {
    match response {
        0 => Ok(true),
        1 => Ok(false),
        other => {
            log::warn!("the ScreenCast portal answered {other}");
            Err(Unanswered::Silent)
        }
    }
}

#[cfg(test)]
#[path = "screencast_portal_tests.rs"]
mod tests;
