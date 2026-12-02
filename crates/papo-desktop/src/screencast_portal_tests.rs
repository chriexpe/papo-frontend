//! The `ScreenCast` portal on a private bus: a fake portal that answers each request as told and
//! serves the session it makes.

use super::*;
use crate::private_bus::PrivateBus;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The stream the fake portal says was picked.
const NODE_ID: u32 = 47;

/// How the fake portal answers `Start`.
#[derive(Clone, Copy)]
enum Pick {
    Stream,
    Cancel,
    Fail,
    Never,
}

struct FakePortal {
    pick: Pick,
    /// The remote handed out: one end of a socket pair.
    remote: UnixStream,
    /// The session the fake made was closed by Papo.
    closed: Arc<AtomicBool>,
    /// A `Start` dialog left unanswered is open, and Papo closed it.
    dialog_open: Arc<tokio::sync::Notify>,
    dialog_closed: Arc<AtomicBool>,
}

/// A request the fake leaves unanswered: its dialog stays open until closed.
struct FakeRequest {
    closed: Arc<AtomicBool>,
}

#[zbus::interface(name = "org.freedesktop.portal.Request")]
impl FakeRequest {
    fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }
}

struct FakeSession {
    closed: Arc<AtomicBool>,
}

#[zbus::interface(name = "org.freedesktop.portal.Session")]
impl FakeSession {
    fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }
}

/// Answers the request made with `options` with `response` and `results`.
async fn respond(
    header: &zbus::message::Header<'_>,
    connection: &zbus::Connection,
    options: &HashMap<String, OwnedVariant>,
    response: Option<u32>,
    results: HashMap<&str, Variant<'_>>,
) -> OwnedObjectPath {
    let path = crate::portal_request::fake_request_path(header, options);
    if let Some(response) = response {
        connection
            .emit_signal(
                header.sender(),
                path.as_str(),
                "org.freedesktop.portal.Request",
                "Response",
                &(response, results),
            )
            .await
            .unwrap();
    }
    OwnedObjectPath::try_from(path).unwrap()
}

#[zbus::interface(name = "org.freedesktop.portal.ScreenCast")]
impl FakePortal {
    async fn create_session(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] connection: &zbus::Connection,
        options: HashMap<String, OwnedVariant>,
    ) -> OwnedObjectPath {
        let sender = header
            .sender()
            .map(|name| name.trim_start_matches(':').replace('.', "_"))
            .unwrap_or_default();
        let token = options
            .get("session_handle_token")
            .and_then(|value| String::try_from(value.clone()).ok())
            .unwrap_or_default();
        let session = format!("/org/freedesktop/portal/desktop/session/{sender}/{token}");
        connection
            .object_server()
            .at(
                session.as_str(),
                FakeSession {
                    closed: Arc::clone(&self.closed),
                },
            )
            .await
            .unwrap();
        let results = HashMap::from([("session_handle", Variant::from(session.as_str()))]);
        respond(&header, connection, &options, Some(0), results).await
    }

    async fn select_sources(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] connection: &zbus::Connection,
        session_handle: OwnedObjectPath,
        options: HashMap<String, OwnedVariant>,
    ) -> OwnedObjectPath {
        assert!(
            session_handle.as_str().contains("/session/"),
            "the session made"
        );
        assert_eq!(
            options
                .get("types")
                .and_then(|value| u32::try_from(value.clone()).ok()),
            Some(MONITOR | WINDOW),
            "a screen or a window"
        );
        assert!(
            !options.contains_key("persist_mode"),
            "the choice is never remembered"
        );
        respond(&header, connection, &options, Some(0), HashMap::new()).await
    }

    async fn start(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] connection: &zbus::Connection,
        session_handle: OwnedObjectPath,
        parent_window: String,
        options: HashMap<String, OwnedVariant>,
    ) -> OwnedObjectPath {
        assert!(
            session_handle.as_str().contains("/session/"),
            "the session made"
        );
        assert_eq!(parent_window, "", "no parent window to name");
        let stream: (u32, HashMap<&str, Variant<'_>>) = (NODE_ID, HashMap::new());
        let (response, results) = match self.pick {
            Pick::Stream => (
                Some(0),
                HashMap::from([("streams", Variant::from(vec![stream]))]),
            ),
            Pick::Cancel => (Some(1), HashMap::new()),
            Pick::Fail => (Some(2), HashMap::new()),
            Pick::Never => (None, HashMap::new()),
        };
        if response.is_none() {
            let path = crate::portal_request::fake_request_path(&header, &options);
            let request = FakeRequest {
                closed: Arc::clone(&self.dialog_closed),
            };
            connection
                .object_server()
                .at(path.as_str(), request)
                .await
                .unwrap();
            self.dialog_open.notify_one();
        }
        respond(&header, connection, &options, response, results).await
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "zbus hands an interface method its arguments by value"
    )]
    fn open_pipe_wire_remote(
        &self,
        session_handle: OwnedObjectPath,
        options: HashMap<String, OwnedVariant>,
    ) -> zbus::OwnedFd {
        assert!(
            session_handle.as_str().contains("/session/"),
            "the session made"
        );
        assert!(options.is_empty(), "Papo asks for the remote as it comes");
        self.remote.as_fd().try_clone_to_owned().unwrap().into()
    }

    #[zbus(property)]
    #[expect(
        clippy::unused_self,
        reason = "zbus serves a property from a method on the interface"
    )]
    fn available_cursor_modes(&self) -> u32 {
        CURSOR_HIDDEN | CURSOR_EMBEDDED
    }

    #[zbus(property)]
    #[expect(
        clippy::unused_self,
        reason = "zbus serves a property from a method on the interface"
    )]
    fn available_source_types(&self) -> u32 {
        MONITOR | WINDOW | 4
    }
}

/// What asking a fake portal came to, and what Papo closed there.
struct Asked {
    choice: ScreenChoice,
    session_closed: Arc<AtomicBool>,
    dialog_closed: Arc<AtomicBool>,
    portal: zbus::Connection,
    _bus: PrivateBus,
    _app: zbus::Connection,
}

/// Asks a fake portal that picks as `pick`, waiting `wait` for each answer; if `abandon`, the
/// choice is given up once the `Start` dialog is open.
async fn ask(pick: Pick, wait: Duration, abandon: bool) -> Asked {
    let bus = PrivateBus::start();
    let session_closed = Arc::new(AtomicBool::new(false));
    let dialog_closed = Arc::new(AtomicBool::new(false));
    let dialog_open = Arc::new(tokio::sync::Notify::new());
    let portal = bus
        .builder()
        .name("org.freedesktop.portal.Desktop")
        .serve_at(
            "/org/freedesktop/portal/desktop",
            FakePortal {
                pick,
                remote: UnixStream::pair().unwrap().0,
                closed: Arc::clone(&session_closed),
                dialog_open: Arc::clone(&dialog_open),
                dialog_closed: Arc::clone(&dialog_closed),
            },
        )
        .build()
        .await
        .unwrap();
    let app = bus.connect().await;
    let abandoned = async {
        if abandon {
            dialog_open.notified().await;
        } else {
            std::future::pending::<()>().await;
        }
    };
    // A fake whose check fails answers nothing: the test fails rather than waits.
    let choice = tokio::time::timeout(
        Duration::from_secs(10),
        choose_within(&app, 1, wait, abandoned),
    )
    .await
    .expect("the fake portal answered every request");
    Asked {
        choice,
        session_closed,
        dialog_closed,
        portal,
        _bus: bus,
        _app: app,
    }
}

#[tokio::test]
async fn a_picked_screen_hands_over_its_stream_and_remote_and_closes_when_told() {
    let asked = ask(Pick::Stream, ANSWER_WAIT, false).await;
    let ScreenChoice::Chosen(session) = asked.choice else {
        panic!("{:?}", asked.choice);
    };
    let (_remote, node_id, closer, _closing) = session.split();
    assert_eq!(node_id, NODE_ID);
    assert!(
        !asked.session_closed.load(Ordering::Acquire),
        "open while shared"
    );
    closer.close().await;
    assert!(asked.session_closed.load(Ordering::Acquire));
}

#[tokio::test]
async fn closing_the_dialog_is_no_failure_and_leaves_no_session() {
    let asked = ask(Pick::Cancel, ANSWER_WAIT, false).await;
    assert!(
        matches!(asked.choice, ScreenChoice::Cancelled),
        "{:?}",
        asked.choice
    );
    assert!(asked.session_closed.load(Ordering::Acquire));
}

#[tokio::test]
async fn a_portal_that_fails_or_never_answers_leaves_no_session_or_dialog() {
    let asked = ask(Pick::Fail, ANSWER_WAIT, false).await;
    assert!(
        matches!(asked.choice, ScreenChoice::Failed),
        "{:?}",
        asked.choice
    );
    assert!(asked.session_closed.load(Ordering::Acquire));
    // The fake never answers, so the outcome doesn't hang on the clock; the wait is short only
    // to end the test soon.
    let asked = ask(Pick::Never, Duration::from_millis(50), false).await;
    assert!(
        matches!(asked.choice, ScreenChoice::Failed),
        "{:?}",
        asked.choice
    );
    assert!(asked.dialog_closed.load(Ordering::Acquire), "its dialog");
    assert!(asked.session_closed.load(Ordering::Acquire));
}

#[tokio::test]
async fn a_choice_given_up_closes_its_open_dialog_and_its_session() {
    let asked = ask(Pick::Never, ANSWER_WAIT, true).await;
    assert!(
        matches!(asked.choice, ScreenChoice::Cancelled),
        "{:?}",
        asked.choice
    );
    assert!(asked.dialog_closed.load(Ordering::Acquire), "its dialog");
    assert!(asked.session_closed.load(Ordering::Acquire));
}

#[tokio::test]
async fn the_system_closing_the_session_is_heard() {
    let asked = ask(Pick::Stream, ANSWER_WAIT, false).await;
    let ScreenChoice::Chosen(session) = asked.choice else {
        panic!("{:?}", asked.choice);
    };
    let path = session.session.inner().path().to_owned();
    let (_remote, _node_id, _closer, closing) = session.split();
    let details: HashMap<&str, Variant<'_>> = HashMap::new();
    asked
        .portal
        .emit_signal(
            None::<&str>,
            path.as_str(),
            "org.freedesktop.portal.Session",
            "Closed",
            &(details,),
        )
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), closing.closed())
        .await
        .expect("the close is heard");
}

#[tokio::test]
async fn a_desktop_without_the_portal_says_so() {
    let bus = PrivateBus::start();
    let app = bus.connect().await;
    assert!(matches!(
        choose_within(&app, 1, ANSWER_WAIT, std::future::pending()).await,
        ScreenChoice::NoPortal
    ));
}
