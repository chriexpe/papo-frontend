//! The `GlobalShortcuts` portal (`org.freedesktop.portal.GlobalShortcuts`, `docs/design.md`
//! §17.9 "Shortcuts anywhere"): Papo's three shortcuts (push to talk, the microphone, the
//! sound), which work while another app has the focus. On Wayland an app can't read keys
//! another app has, so the desktop binds them: Papo names them and suggests no key; the person
//! sets the keys in the desktop's own dialog (`ConfigureShortcuts`, portal version 2).
//!
//! Owns one registration: the host app id (`org.freedesktop.host.portal.Registry`, so the
//! desktop files the shortcuts under Papo's id outside a sandbox; a sandbox's own id wins), the
//! session (`CreateSession`), the shortcuts (`BindShortcuts`) and their keys as the desktop
//! describes them, the signals of this session only (`Activated`, `Deactivated`,
//! `ShortcutsChanged`), and its end: closing it, or hearing the desktop close it. What a
//! shortcut does is the shell's (`shell/global_shortcuts.rs`); waiting for each answer is
//! `portal_request.rs`'s.

use std::collections::HashMap;
use std::time::Duration;

use futures_util::StreamExt;
use zbus::{OwnedObjectPath, Variant, zvariant::OwnedVariant};

use crate::portal_request::{Pending, Unanswered};

/// How long each answer is waited for; long enough for a desktop that asks the person.
const ANSWER_WAIT: Duration = Duration::from_secs(300);

/// The tokens the requests' paths end in; one registration at a time is the shell's.
const CREATE_TOKEN: &str = "papo_shortcuts_create";
const BIND_TOKEN: &str = "papo_shortcuts_bind";
const SESSION_TOKEN: &str = "papo_shortcuts";

/// Shortcuts as the portal lists them: each id with its properties.
type Listed = Vec<(String, HashMap<String, OwnedVariant>)>;

/// The portal version that has `ConfigureShortcuts`.
const CONFIGURE_VERSION: u32 = 2;

#[zbus::proxy(
    interface = "org.freedesktop.portal.GlobalShortcuts",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait GlobalShortcuts {
    fn create_session(&self, options: HashMap<&str, Variant<'_>>) -> zbus::Result<OwnedObjectPath>;

    fn bind_shortcuts(
        &self,
        session_handle: &OwnedObjectPath,
        shortcuts: Vec<(&str, HashMap<&str, Variant<'_>>)>,
        parent_window: &str,
        options: HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<OwnedObjectPath>;

    fn configure_shortcuts(
        &self,
        session_handle: &OwnedObjectPath,
        parent_window: &str,
        options: HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<()>;

    // Portals spell it in lower case, unlike zbus's default name.
    #[zbus(property, name = "version")]
    fn version(&self) -> zbus::Result<u32>;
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

/// One of Papo's shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Shortcut {
    /// Push to talk: held to send.
    PushToTalk,
    /// Turns the microphone on or off.
    Microphone,
    /// Turns the sound on or off.
    Sound,
}

impl Shortcut {
    /// All three, as they are bound.
    pub(crate) const ALL: [Shortcut; 3] =
        [Shortcut::PushToTalk, Shortcut::Microphone, Shortcut::Sound];

    /// Its id at the portal: kept across releases, so the desktop keeps the person's keys.
    fn id(self) -> &'static str {
        match self {
            Shortcut::PushToTalk => "push-to-talk",
            Shortcut::Microphone => "toggle-microphone",
            Shortcut::Sound => "toggle-sound",
        }
    }

    fn of_id(id: &str) -> Option<Shortcut> {
        Shortcut::ALL
            .into_iter()
            .find(|shortcut| shortcut.id() == id)
    }
}

/// The keys the desktop has for each shortcut, as it describes them ("Meta+Space"); none for
/// one the person hasn't set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Triggers(HashMap<Shortcut, String>);

impl Triggers {
    /// Whether the desktop has no key for any shortcut.
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The key set for `shortcut`, as the desktop describes it.
    pub(crate) fn of(&self, shortcut: Shortcut) -> Option<&str> {
        self.0.get(&shortcut).map(String::as_str)
    }

    /// The same keys with `shortcut` set to `key`.
    #[cfg(test)]
    pub(crate) fn with(mut self, shortcut: Shortcut, key: &str) -> Triggers {
        self.0.insert(shortcut, key.to_owned());
        self
    }

    /// From the portal's list of shortcuts and their properties.
    fn read(shortcuts: &Listed) -> Triggers {
        Triggers(
            shortcuts
                .iter()
                .filter_map(|(id, properties)| {
                    let shortcut = Shortcut::of_id(id)?;
                    let trigger = properties
                        .get("trigger_description")
                        .and_then(|value| String::try_from(value.clone()).ok())
                        .filter(|trigger| !trigger.trim().is_empty())?;
                    Some((shortcut, trigger))
                })
                .collect(),
        )
    }
}

/// What happened to the registration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Signal {
    /// A shortcut's key went down.
    Activated(Shortcut),
    /// A shortcut's key came up.
    Deactivated(Shortcut),
    /// The person changed the keys.
    Changed(Triggers),
    /// The desktop closed the session, or the portal went away: no shortcut works anymore.
    Closed,
}

/// Why no registration was made.
#[derive(Debug)]
pub(crate) enum Refused {
    /// There is no `GlobalShortcuts` portal here.
    NoPortal,
    /// The portal failed, or the person declined in its dialog.
    Failed,
}

/// Papo's shortcuts, bound in a session of their own.
pub(crate) struct Registration {
    portal: GlobalShortcutsProxy<'static>,
    session: SessionProxy<'static>,
    handle: OwnedObjectPath,
    version: u32,
    triggers: Triggers,
    /// Every signal of the portal's `GlobalShortcuts`, in the order sent: a key's release never
    /// overtakes its press.
    signals: zbus::MessageStream,
    closed: ClosedStream,
}

/// The portal's version here, or `None` without one.
pub(crate) async fn available(connection: &zbus::Connection) -> Option<u32> {
    let portal = GlobalShortcutsProxy::new(connection).await.ok()?;
    portal.version().await.ok()
}

/// Registers Papo's shortcuts over `connection`, named as `describe` says. Make the
/// connection for it alone: the host app id must be its first portal call.
pub(crate) async fn register(
    connection: &zbus::Connection,
    app_id: &str,
    describe: impl Fn(Shortcut) -> String,
) -> Result<Registration, Refused> {
    register_within(connection, app_id, describe, ANSWER_WAIT).await
}

/// [`register`], waiting `wait` for each answer.
async fn register_within(
    connection: &zbus::Connection,
    app_id: &str,
    describe: impl Fn(Shortcut) -> String,
    wait: Duration,
) -> Result<Registration, Refused> {
    name_the_app(connection, app_id).await;
    let portal = GlobalShortcutsProxy::new(connection)
        .await
        .map_err(|_| Refused::NoPortal)?;
    let version = portal.version().await.map_err(|error| {
        log::info!("no GlobalShortcuts portal: {error}");
        Refused::NoPortal
    })?;
    // Heard before the session exists, so nothing it says is missed.
    let signals = portal_signals(connection).await.map_err(|error| {
        log::warn!("the GlobalShortcuts portal's signals couldn't be heard: {error}");
        Refused::Failed
    })?;
    let handle = create_session(connection, &portal, wait)
        .await
        .map_err(|error| {
            log::warn!("the GlobalShortcuts portal made no session: {error:?}");
            Refused::Failed
        })?;
    let session = SessionProxy::builder(connection)
        .path(handle.clone())
        .build()
        .await
        .map_err(|_| Refused::Failed)?;
    let closed = session
        .receive_closed()
        .await
        .map_err(|_| Refused::Failed)?;
    let mut registration = Registration {
        portal,
        session,
        handle,
        version,
        triggers: Triggers::default(),
        signals,
        closed,
    };
    match registration.bind(connection, &describe, wait).await {
        Ok(triggers) => {
            registration.triggers = triggers;
            Ok(registration)
        }
        Err(error) => {
            log::warn!("the GlobalShortcuts portal bound nothing: {error:?}");
            registration.close().await;
            Err(Refused::Failed)
        }
    }
}

impl Registration {
    /// The keys the desktop has for each shortcut now.
    pub(crate) fn triggers(&self) -> &Triggers {
        &self.triggers
    }

    /// Whether the desktop's own dialog can open (`ConfigureShortcuts`).
    pub(crate) fn configurable(&self) -> bool {
        self.version >= CONFIGURE_VERSION
    }

    /// Opens the desktop's own dialog for Papo's shortcuts. A portal without the dialog asks
    /// for the shortcuts again instead, which is where such a desktop lets the person set them.
    pub(crate) async fn configure(
        &mut self,
        connection: &zbus::Connection,
        describe: impl Fn(Shortcut) -> String,
    ) {
        if self.configurable() {
            let configured = self
                .portal
                .configure_shortcuts(&self.handle, "", HashMap::new())
                .await;
            if let Err(error) = configured {
                log::warn!("the desktop's shortcut dialog didn't open: {error}");
            }
            return;
        }
        match self.bind(connection, &describe, ANSWER_WAIT).await {
            Ok(triggers) => self.triggers = triggers,
            Err(error) => log::warn!("the shortcuts weren't bound again: {error:?}"),
        }
    }

    /// The next thing that happens to this registration; only its own session's signals count.
    pub(crate) async fn next(&mut self) -> Signal {
        loop {
            let message = tokio::select! {
                message = self.signals.next() => message,
                _ = self.closed.next() => return Signal::Closed,
            };
            let Some(Ok(message)) = message else {
                return Signal::Closed;
            };
            if let Some(signal) = self.read(&message) {
                return signal;
            }
        }
    }

    /// What `message` says to this session, if it is one of the portal's signals to it.
    fn read(&mut self, message: &zbus::Message) -> Option<Signal> {
        let header = message.header();
        let body = message.body();
        match header.member()?.as_str() {
            member @ ("Activated" | "Deactivated") => {
                let (handle, id, _timestamp, _options): (
                    OwnedObjectPath,
                    String,
                    u64,
                    HashMap<String, OwnedVariant>,
                ) = body.deserialize().ok()?;
                if handle != self.handle {
                    return None;
                }
                let shortcut = Shortcut::of_id(&id)?;
                Some(if member == "Activated" {
                    Signal::Activated(shortcut)
                } else {
                    Signal::Deactivated(shortcut)
                })
            }
            "ShortcutsChanged" => {
                let (handle, shortcuts): (OwnedObjectPath, Listed) = body.deserialize().ok()?;
                if handle != self.handle {
                    return None;
                }
                self.triggers = Triggers::read(&shortcuts);
                Some(Signal::Changed(self.triggers.clone()))
            }
            _ => None,
        }
    }

    /// Closes the session: the desktop forgets the session, never the person's keys.
    pub(crate) async fn close(self) {
        if let Err(error) = self.session.close().await {
            log::info!("the shortcuts' session didn't close: {error}");
        }
    }

    /// `BindShortcuts`: the keys the desktop has for each shortcut.
    async fn bind(
        &self,
        connection: &zbus::Connection,
        describe: &impl Fn(Shortcut) -> String,
        wait: Duration,
    ) -> Result<Triggers, Unanswered> {
        let descriptions: Vec<(Shortcut, String)> = Shortcut::ALL
            .into_iter()
            .map(|shortcut| (shortcut, describe(shortcut)))
            .collect();
        // No preferred key: none is taken from the person's desktop without them setting it.
        let shortcuts = descriptions
            .iter()
            .map(|(shortcut, description)| {
                (
                    shortcut.id(),
                    HashMap::from([("description", Variant::from(description.as_str()))]),
                )
            })
            .collect();
        let pending = Pending::subscribe(connection, BIND_TOKEN).await?;
        let options = HashMap::from([("handle_token", Variant::from(pending.token()))]);
        let request = self
            .portal
            .bind_shortcuts(&self.handle, shortcuts, "", options)
            .await?;
        let answer = pending.answer(connection, &request, wait).await?;
        if answer.response != 0 {
            log::info!("the GlobalShortcuts portal answered {}", answer.response);
            return Err(Unanswered::Silent);
        }
        let bound = answer
            .results
            .get("shortcuts")
            .and_then(|value| Listed::try_from(value.clone()).ok())
            .unwrap_or_default();
        Ok(Triggers::read(&bound))
    }
}

/// Tells the portal Papo's app id; outside a sandbox the desktop knows Papo by it. Refused in
/// a sandbox (its own id stands) and on portals without the registry: either way Papo goes on.
async fn name_the_app(connection: &zbus::Connection, app_id: &str) {
    let named = connection
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.host.portal.Registry"),
            "Register",
            &(app_id, HashMap::<&str, Variant<'_>>::new()),
        )
        .await;
    if let Err(error) = named {
        log::debug!("the portal wasn't told the app id: {error}");
    }
}

/// The portal's `GlobalShortcuts` signals, as one stream in the order they were sent.
async fn portal_signals(connection: &zbus::Connection) -> zbus::Result<zbus::MessageStream> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.GlobalShortcuts")
        .path("/org/freedesktop/portal/desktop")
        .build()?;
    zbus::MessageStream::for_match_rule(rule, connection, None).await
}

/// `CreateSession`: the new session's handle.
async fn create_session(
    connection: &zbus::Connection,
    portal: &GlobalShortcutsProxy<'_>,
    wait: Duration,
) -> Result<OwnedObjectPath, Unanswered> {
    let pending = Pending::subscribe(connection, CREATE_TOKEN).await?;
    let options = HashMap::from([
        ("handle_token", Variant::from(pending.token())),
        ("session_handle_token", Variant::from(SESSION_TOKEN)),
    ]);
    let request = portal.create_session(options).await?;
    let answer = pending.answer(connection, &request, wait).await?;
    if answer.response != 0 {
        log::info!("the GlobalShortcuts portal answered {}", answer.response);
        return Err(Unanswered::Silent);
    }
    // A string in the specification; some portals have sent an object path.
    answer
        .results
        .get("session_handle")
        .and_then(|value| {
            String::try_from(value.clone())
                .ok()
                .and_then(|path| OwnedObjectPath::try_from(path).ok())
                .or_else(|| OwnedObjectPath::try_from(value.clone()).ok())
        })
        .ok_or(Unanswered::Silent)
}

#[cfg(test)]
#[path = "global_shortcuts_tests.rs"]
mod tests;
