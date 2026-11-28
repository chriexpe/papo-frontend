//! Whether a system tray shows Papo's icon now (`docs/design.md` §6, §8):
//! a `StatusNotifierWatcher` owns its name on the session bus and has a host
//! registered (a panel that draws items). Without one (GNOME without its
//! extension, a bare compositor) a tray icon would be invisible, so closing
//! must quit and starting hidden must not happen.
//!
//! Owns the watch: the first answer, then one at every change of the
//! watcher's name or its hosts. What the app does with it is the shell's.

use futures_util::StreamExt;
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
}

impl TrayHosts {
    /// Starts watching on `connection`.
    pub(super) async fn watch(connection: Connection) -> TrayHosts {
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
        TrayHosts {
            bus,
            watcher,
            changes,
            reported: None,
            unasked: true,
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
    /// at once, then one after any change of the watcher's name or hosts.
    /// A watch that can't go on answers none once, so the app never hides
    /// to a tray it can no longer see, then never again.
    pub(super) async fn next(&mut self) -> bool {
        loop {
            if self.unasked {
                let now = self.changes.is_some() && self.ask().await;
                self.unasked = false;
                if self.reported != Some(now) {
                    self.reported = Some(now);
                    return now;
                }
            }
            let Some(changes) = self.changes.as_mut() else {
                return std::future::pending().await;
            };
            tokio::select! {
                Some(_) = changes.owners.next() => {}
                Some(_) = changes.registered.next() => {}
                Some(_) = changes.unregistered.next() => {}
                else => self.changes = None,
            }
            self.unasked = true;
        }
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
