//! Whether a system tray shows Papo's icon now (`docs/design.md` §6, §8):
//! a `StatusNotifierWatcher` owns its name on the session bus and has a host
//! registered (a panel that draws items). Without one (GNOME without its
//! extension, a bare compositor) a tray icon would be invisible, so closing
//! must quit and starting hidden must not happen.
//!
//! Owns the watch: the first answer, then one at every change of the
//! watcher's name or its hosts. What the app does with it is the shell's.

use std::time::Duration;

use futures_util::StreamExt;
use tokio::time::Instant;
use zbus::Connection;
use zbus::fdo::DBusProxy;
use zbus::names::BusName;

/// The watcher's well-known name.
const WATCHER: &str = "org.kde.StatusNotifierWatcher";

#[zbus::proxy(
    interface = "org.kde.StatusNotifierWatcher",
    default_service = "org.kde.StatusNotifierWatcher",
    default_path = "/StatusNotifierWatcher"
)]
trait Watcher {
    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> zbus::Result<bool>;
    #[zbus(signal)]
    fn status_notifier_host_registered(&self) -> zbus::Result<()>;
    #[zbus(signal)]
    fn status_notifier_host_unregistered(&self) -> zbus::Result<()>;
}

/// What says the answer may have changed.
struct Changes {
    owners: zbus::fdo::NameOwnerChangedStream,
    registered: StatusNotifierHostRegisteredStream,
    unregistered: StatusNotifierHostUnregisteredStream,
}

/// The watch over one session bus connection.
pub(super) struct TrayHosts {
    bus: Option<DBusProxy<'static>>,
    watcher: Option<WatcherProxy<'static>>,
    /// Subscribed before the first answer is read, so no change between the
    /// two is missed; none once the bus can't be watched.
    changes: Option<Changes>,
    /// The last answer reported.
    reported: Option<bool>,
    /// Something changed and has not been asked about yet: kept across a
    /// cancelled `next`, so no change is lost.
    unasked: bool,
    /// Until when a first "no tray" waits for a host to register before it
    /// is reported: a start hidden at login, before the panel has its tray.
    /// A deadline, so a cancelled `next` does not cut the wait short.
    grace_until: Option<Instant>,
}

impl TrayHosts {
    /// Starts watching on `connection`. A first "no tray" waits up to
    /// `first_grace` for a host.
    pub(super) async fn watch(connection: Connection, first_grace: Duration) -> TrayHosts {
        let bus = DBusProxy::new(&connection).await.ok();
        // Built without asking the watcher for anything, so it works before
        // a watcher exists.
        let watcher = WatcherProxy::builder(&connection)
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await
            .ok();
        let changes = match (&bus, &watcher) {
            (Some(bus), Some(watcher)) => changes(bus, watcher).await,
            _ => None,
        };
        // A watch that can't run has nothing to wait for.
        let grace_until =
            (changes.is_some() && !first_grace.is_zero()).then(|| Instant::now() + first_grace);
        TrayHosts {
            bus,
            watcher,
            changes,
            reported: None,
            unasked: true,
            grace_until,
        }
    }

    /// Whether a tray host is registered now. A watcher that does not
    /// answer counts as none.
    async fn ask(&self) -> bool {
        let (Some(bus), Some(watcher)) = (&self.bus, &self.watcher) else {
            return false;
        };
        let Ok(name) = BusName::try_from(WATCHER) else {
            return false;
        };
        if !bus.name_has_owner(name).await.unwrap_or(false) {
            return false;
        }
        watcher
            .is_status_notifier_host_registered()
            .await
            .unwrap_or(false)
    }

    /// The next answer that differs from the last reported: the first one
    /// at once (within the grace, once a host registers or the grace ends),
    /// then one after any change of the watcher's name or hosts. A watch
    /// that can't go on answers none once, so the app never hides to a tray
    /// it can no longer see, then never again.
    pub(super) async fn next(&mut self) -> bool {
        loop {
            if self.unasked {
                let now = self.changes.is_some() && self.ask().await;
                self.unasked = false;
                if self.reported != Some(now) && !self.waits_for_a_host(now) {
                    self.reported = Some(now);
                    return now;
                }
            }
            let Some(changes) = self.changes.as_mut() else {
                return std::future::pending().await;
            };
            let grace_until = self.grace_until.filter(|_| self.reported.is_none());
            tokio::select! {
                Some(_) = changes.owners.next() => {}
                Some(_) = changes.registered.next() => {}
                Some(_) = changes.unregistered.next() => {}
                () = sleep_until(grace_until), if grace_until.is_some() => {
                    self.grace_until = None;
                }
                else => self.changes = None,
            }
            self.unasked = true;
        }
    }

    /// Whether a first "no tray" (`now` false) waits on, within the grace.
    fn waits_for_a_host(&self, now: bool) -> bool {
        let within = self.grace_until.is_some_and(|until| Instant::now() < until);
        !now && self.reported.is_none() && self.changes.is_some() && within
    }
}

/// Sleeps until `until`; at once without one.
async fn sleep_until(until: Option<Instant>) {
    if let Some(until) = until {
        tokio::time::sleep_until(until).await;
    }
}

/// The streams that say something may have changed.
async fn changes(bus: &DBusProxy<'static>, watcher: &WatcherProxy<'static>) -> Option<Changes> {
    let owners = bus
        .receive_name_owner_changed_with_args(&[(0, WATCHER)])
        .await
        .ok()?;
    let registered = watcher
        .receive_status_notifier_host_registered()
        .await
        .ok()?;
    let unregistered = watcher
        .receive_status_notifier_host_unregistered()
        .await
        .ok()?;
    Some(Changes {
        owners,
        registered,
        unregistered,
    })
}

#[cfg(test)]
mod tests {
    //! The watch on a private bus, with a watcher of the test's own.

    use super::*;
    use crate::private_bus::PrivateBus;

    /// A `StatusNotifierWatcher` with a host registered or not.
    struct FakeWatcher {
        host: bool,
    }

    #[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
    impl FakeWatcher {
        #[zbus(property)]
        fn is_status_notifier_host_registered(&self) -> bool {
            self.host
        }
    }

    async fn serve_watcher(bus: &PrivateBus, host: bool) -> Connection {
        bus.builder()
            .name(WATCHER)
            .serve_at("/StatusNotifierWatcher", FakeWatcher { host })
            .build()
            .await
            .unwrap()
    }

    /// A long grace: the tests end when the answer comes, never by it.
    const LONG_GRACE: Duration = Duration::from_secs(600);

    #[tokio::test]
    async fn a_registered_host_answers_at_once_and_none_without_a_grace() {
        let bus = PrivateBus::start();
        let mut none = TrayHosts::watch(bus.connect().await, Duration::ZERO).await;
        assert!(!none.next().await);
        let _watcher = serve_watcher(&bus, true).await;
        assert!(none.next().await, "the watcher came with a host");
        let mut hosts = TrayHosts::watch(bus.connect().await, LONG_GRACE).await;
        assert!(hosts.next().await);
    }

    #[tokio::test]
    async fn within_the_grace_no_tray_waits_for_one_even_across_a_cancelled_wait() {
        let bus = PrivateBus::start();
        let mut hosts = TrayHosts::watch(bus.connect().await, LONG_GRACE).await;
        // Another branch wins the select while the grace runs.
        let cancelled = tokio::time::timeout(Duration::from_millis(50), hosts.next()).await;
        assert!(cancelled.is_err(), "no tray yet is not reported");
        let _watcher = serve_watcher(&bus, true).await;
        assert!(hosts.next().await, "the tray that came is the first answer");
    }
}
