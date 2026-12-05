//! The `GlobalShortcuts` portal on a private bus: a fake portal that makes a session, binds the
//! shortcuts with the keys a test gives it, opens its dialog, and emits the signals a test asks
//! for, to Papo's session or another.

#![expect(
    clippy::used_underscore_binding,
    reason = "zbus's interface macro reads every argument, those the fake ignores too"
)]

use super::*;
use crate::private_bus::PrivateBus;
use std::sync::{Arc, Mutex, PoisonError};

/// What the fake portal saw and holds.
#[derive(Default)]
struct Seen {
    /// The app id the registry was told.
    app_id: Option<String>,
    /// Each shortcut's id and properties, as bound.
    bound: Vec<(String, HashMap<String, OwnedVariant>)>,
    /// `ConfigureShortcuts` was called.
    configured: bool,
    /// Each session that already ran `BindShortcuts` (real portals reject a second bind on it).
    bound_sessions: Vec<String>,
    /// Every session closed by Papo.
    closed_sessions: Vec<String>,
    /// The latest session the fake made.
    session: Option<String>,
}

type Shared = Arc<Mutex<Seen>>;

fn lock(seen: &Shared) -> std::sync::MutexGuard<'_, Seen> {
    seen.lock().unwrap_or_else(PoisonError::into_inner)
}

struct FakePortal {
    version: u32,
    /// The keys the desktop has: (id, trigger description).
    keys: Vec<(&'static str, &'static str)>,
    seen: Shared,
}

struct FakeRegistry {
    seen: Shared,
}

#[zbus::interface(name = "org.freedesktop.host.portal.Registry")]
impl FakeRegistry {
    fn register(&self, app_id: String, _options: HashMap<String, OwnedVariant>) {
        lock(&self.seen).app_id = Some(app_id);
    }
}

struct FakeSession {
    path: String,
    seen: Shared,
}

#[zbus::interface(name = "org.freedesktop.portal.Session")]
impl FakeSession {
    fn close(&self) {
        lock(&self.seen).closed_sessions.push(self.path.clone());
    }
}

/// Answers the request made with `options` with `response` and `results`.
async fn respond(
    header: &zbus::message::Header<'_>,
    connection: &zbus::Connection,
    options: &HashMap<String, OwnedVariant>,
    response: u32,
    results: HashMap<&str, Variant<'_>>,
) -> OwnedObjectPath {
    let path = crate::portal_request::fake_request_path(header, options);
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
    OwnedObjectPath::try_from(path).unwrap()
}

#[zbus::interface(name = "org.freedesktop.portal.GlobalShortcuts")]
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
            .unwrap_or_else(|| SESSION_TOKEN.to_owned());
        let session = format!("/org/freedesktop/portal/desktop/session/{sender}/{token}");
        connection
            .object_server()
            .at(
                session.as_str(),
                FakeSession {
                    path: session.clone(),
                    seen: Arc::clone(&self.seen),
                },
            )
            .await
            .unwrap();
        lock(&self.seen).session = Some(session.clone());
        let results = HashMap::from([("session_handle", Variant::from(session.as_str()))]);
        respond(&header, connection, &options, 0, results).await
    }

    async fn bind_shortcuts(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] connection: &zbus::Connection,
        session_handle: OwnedObjectPath,
        shortcuts: Vec<(String, HashMap<String, OwnedVariant>)>,
        _parent_window: String,
        options: HashMap<String, OwnedVariant>,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        {
            let mut seen = lock(&self.seen);
            if seen
                .bound_sessions
                .iter()
                .any(|s| s == session_handle.as_str())
            {
                return Err(zbus::fdo::Error::Failed("Invalid state".to_owned()));
            }
            seen.bound_sessions.push(session_handle.to_string());
            seen.bound.clone_from(&shortcuts);
        }
        let bound: Vec<(String, HashMap<String, OwnedVariant>)> = shortcuts
            .into_iter()
            .map(|(id, mut properties)| {
                if let Some((_, key)) = self.keys.iter().find(|(own, _)| *own == id) {
                    properties.insert(
                        "trigger_description".to_owned(),
                        OwnedVariant::try_from(Variant::from(*key)).unwrap(),
                    );
                }
                (id, properties)
            })
            .collect();
        let results = HashMap::from([("shortcuts", Variant::from(bound))]);
        Ok(respond(&header, connection, &options, 0, results).await)
    }

    fn configure_shortcuts(
        &self,
        _session_handle: OwnedObjectPath,
        _parent_window: String,
        _options: HashMap<String, OwnedVariant>,
    ) {
        lock(&self.seen).configured = true;
    }

    // Portals spell it in lower case, unlike zbus's default name.
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        self.version
    }
}

/// A fake desktop with `keys` set, at portal `version`.
struct Desktop {
    bus: PrivateBus,
    portal: zbus::Connection,
    seen: Shared,
}

impl Desktop {
    async fn start(version: u32, keys: Vec<(&'static str, &'static str)>) -> Desktop {
        let bus = PrivateBus::start();
        let seen = Shared::default();
        let portal = bus
            .builder()
            .name("org.freedesktop.portal.Desktop")
            .serve_at(
                "/org/freedesktop/portal/desktop",
                FakePortal {
                    version,
                    keys,
                    seen: Arc::clone(&seen),
                },
            )
            .serve_at(
                "/org/freedesktop/portal/desktop",
                FakeRegistry {
                    seen: Arc::clone(&seen),
                },
            )
            .build()
            .await
            .unwrap();
        Desktop { bus, portal, seen }
    }

    /// The desktop says `member` of shortcut `id`, to `session` (Papo's when `None`).
    async fn emit(&self, member: &str, id: &str, session: Option<&str>) {
        let papo = lock(&self.seen).session.clone().unwrap();
        let session = OwnedObjectPath::try_from(session.unwrap_or(&papo)).unwrap();
        let options: HashMap<&str, Variant<'_>> = HashMap::new();
        self.portal
            .emit_signal(
                None::<&str>,
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.GlobalShortcuts",
                member,
                &(session, id, 1u64, options),
            )
            .await
            .unwrap();
    }
}

fn describe(shortcut: Shortcut) -> String {
    format!("{shortcut:?}")
}

async fn registered(desktop: &Desktop) -> (zbus::Connection, Registration) {
    let app = desktop.bus.connect().await;
    let registration = register_within(&app, "io.example.Papo", 1, describe, ANSWER_WAIT)
        .await
        .unwrap();
    (app, registration)
}

#[tokio::test]
async fn the_shortcuts_are_bound_with_no_key_suggested_and_the_desktop_s_keys_read() {
    let desktop = Desktop::start(2, vec![("push-to-talk", "Meta+Space")]).await;
    let (_app, registration) = registered(&desktop).await;
    assert_eq!(
        registration.triggers().of(Shortcut::PushToTalk),
        Some("Meta+Space")
    );
    assert_eq!(registration.triggers().of(Shortcut::Microphone), None);
    let seen = lock(&desktop.seen);
    assert_eq!(seen.app_id.as_deref(), Some("io.example.Papo"));
    let ids: Vec<_> = seen.bound.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["push-to-talk", "toggle-microphone", "toggle-sound"]);
    assert!(
        seen.bound
            .iter()
            .all(|(_, properties)| !properties.contains_key("preferred_trigger")),
        "no key is taken from the desktop without the person setting it"
    );
}

#[tokio::test]
async fn only_this_session_s_signals_count() {
    let desktop = Desktop::start(2, Vec::new()).await;
    let (_app, mut registration) = registered(&desktop).await;
    desktop
        .emit(
            "Activated",
            "push-to-talk",
            Some("/org/freedesktop/portal/desktop/session/x/y"),
        )
        .await;
    desktop.emit("Activated", "unknown-shortcut", None).await;
    desktop.emit("Activated", "push-to-talk", None).await;
    desktop.emit("Deactivated", "push-to-talk", None).await;
    desktop.emit("Activated", "toggle-sound", None).await;
    assert_eq!(
        registration.next().await,
        Signal::Activated(Shortcut::PushToTalk)
    );
    assert_eq!(
        registration.next().await,
        Signal::Deactivated(Shortcut::PushToTalk)
    );
    assert_eq!(
        registration.next().await,
        Signal::Activated(Shortcut::Sound)
    );
}

#[tokio::test]
async fn new_keys_are_heard_and_kept() {
    let desktop = Desktop::start(2, Vec::new()).await;
    let (_app, mut registration) = registered(&desktop).await;
    let papo = lock(&desktop.seen).session.clone().unwrap();
    let properties = HashMap::from([("trigger_description", Variant::from("F13"))]);
    desktop
        .portal
        .emit_signal(
            None::<&str>,
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.GlobalShortcuts",
            "ShortcutsChanged",
            &(
                OwnedObjectPath::try_from(papo.as_str()).unwrap(),
                vec![("toggle-microphone", properties)],
            ),
        )
        .await
        .unwrap();
    let Signal::Changed(triggers) = registration.next().await else {
        panic!("the keys changed");
    };
    assert_eq!(triggers.of(Shortcut::Microphone), Some("F13"));
    assert_eq!(registration.triggers(), &triggers);
}

#[tokio::test]
async fn the_desktop_closing_the_session_ends_the_registration() {
    let desktop = Desktop::start(2, Vec::new()).await;
    let (_app, mut registration) = registered(&desktop).await;
    let papo = lock(&desktop.seen).session.clone().unwrap();
    let details: HashMap<&str, Variant<'_>> = HashMap::new();
    desktop
        .portal
        .emit_signal(
            None::<&str>,
            papo.as_str(),
            "org.freedesktop.portal.Session",
            "Closed",
            &(details,),
        )
        .await
        .unwrap();
    assert_eq!(registration.next().await, Signal::Closed);
}

#[tokio::test]
async fn the_desktop_s_dialog_opens_from_version_2_and_version_1_replaces_the_session() {
    let desktop = Desktop::start(2, Vec::new()).await;
    let (_app, registration) = registered(&desktop).await;
    assert!(registration.configurable());
    registration.configure().await;
    assert!(lock(&desktop.seen).configured);
    registration.close().await;
    assert_eq!(lock(&desktop.seen).closed_sessions.len(), 1);

    // On version 1, BindShortcuts cannot run twice on the same session: reconfiguring replaces
    // the session cleanly with a distinct session token.
    let old = Desktop::start(1, vec![("toggle-sound", "Ctrl+Alt+H")]).await;
    let (app, registration) = registered(&old).await;
    assert!(!registration.configurable());
    let first_session = lock(&old.seen).session.clone().unwrap();
    registration.configure().await;
    assert!(!lock(&old.seen).configured, "version 1 has no dialog");
    assert_eq!(
        lock(&old.seen).bound_sessions.len(),
        1,
        "configure never re-binds an already-bound v1 session"
    );
    registration.close().await;
    let second = register_within(&app, "io.example.Papo", 2, describe, ANSWER_WAIT)
        .await
        .unwrap();
    let second_session = lock(&old.seen).session.clone().unwrap();
    assert_ne!(first_session, second_session);
    assert_eq!(lock(&old.seen).closed_sessions, [first_session]);
    assert_eq!(second.triggers().of(Shortcut::Sound), Some("Ctrl+Alt+H"));
    second.close().await;
}

#[tokio::test]
async fn no_portal_is_said_as_such() {
    let bus = PrivateBus::start();
    let app = bus.connect().await;
    assert_eq!(available(&app).await, None);
    let refused = register_within(&app, "io.example.Papo", 1, describe, ANSWER_WAIT).await;
    assert!(
        matches!(refused, Err(Refused::NoPortal)),
        "{:?}",
        refused.err()
    );
}

/// On this machine's real desktop, at hand: registers Papo's shortcuts under its app id, opens
/// the desktop's dialog, and prints what the desktop says for two minutes, with the time each
/// came. Writes the three shortcuts (no keys) into the desktop's shortcut settings. Run with
/// `--ignored --nocapture live_desktop_shortcuts`.
#[tokio::test]
#[ignore = "registers with the desktop's real portal and needs a person pressing keys"]
#[expect(
    clippy::print_stdout,
    reason = "a run at hand reports what the desktop said as it says it"
)]
async fn live_desktop_shortcuts() {
    let connection = zbus::Connection::session().await.unwrap();
    println!("portal version: {:?}", available(&connection).await);
    let start = std::time::Instant::now();
    let mut registration = register(&connection, crate::window::APP_ID, 1, describe)
        .await
        .unwrap();
    println!(
        "{:>8.3} s registered; keys: {:?}",
        start.elapsed().as_secs_f64(),
        registration.triggers()
    );
    // `PAPO_LIVE_DIALOG=0` registers only: whether binding again asks the person.
    if std::env::var("PAPO_LIVE_DIALOG").as_deref() != Ok("0") {
        registration.configure().await;
        println!("the desktop's dialog was asked for");
    }
    let end = tokio::time::sleep(Duration::from_secs(120));
    tokio::pin!(end);
    loop {
        tokio::select! {
            signal = registration.next() => {
                println!("{:>8.3} s {signal:?}", start.elapsed().as_secs_f64());
                if signal == Signal::Closed {
                    return;
                }
            }
            () = &mut end => break,
        }
    }
    registration.close().await;
}
