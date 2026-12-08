//! Channel-independent observable account affordances, including servers with no readable channel.

use crate::{CapabilityService, ServerCapabilities};
use futures_util::{Stream, StreamExt, stream};
use papo_sdk::{
    Generation,
    permissions::{GlobalPermissions, PermissionDataError},
};
use std::pin::Pin;

/// Fresh account permissions and derived administrative actions, from one resource image.
#[derive(Clone, Debug)]
pub struct AccountCapabilityView {
    /// Current connection generation.
    pub generation: Generation,
    /// Global permission evidence; unavailable remains explicit.
    pub global: Result<GlobalPermissions, PermissionDataError>,
    /// Actual backend administrative gates, independent of channel visibility.
    pub server: Result<ServerCapabilities, PermissionDataError>,
}

/// Atomic account baseline with coalescing updates.
pub struct AccountCapabilitySubscription {
    /// Baseline captured after subscribing to its source watches.
    pub snapshot: AccountCapabilityView,
    /// Resource and connection changes until account revocation.
    pub stream: Pin<Box<dyn Stream<Item = AccountCapabilityView> + Send>>,
}

impl CapabilityService {
    /// Observes account-level grants without inventing a representative channel.
    #[must_use]
    pub fn subscribe_account(&self) -> AccountCapabilitySubscription {
        let mut resources = self.session.subscribe_resources();
        let mut connection = self.session.subscribe_connection();
        resources.borrow_and_update();
        connection.borrow_and_update();
        let snapshot = self.account_view();
        let stream = stream::unfold(
            (resources, connection, self.clone()),
            |(mut resources, mut connection, service)| async move {
                tokio::select! {
                    result = resources.changed() => result.ok()?,
                    result = connection.changed() => result.ok()?,
                }
                if service.session.is_closed() {
                    return None;
                }
                resources.borrow_and_update();
                connection.borrow_and_update();
                Some((service.account_view(), (resources, connection, service)))
            },
        );
        AccountCapabilitySubscription {
            snapshot,
            stream: Box::pin(stream.fuse()),
        }
    }

    fn account_view(&self) -> AccountCapabilityView {
        let evaluated = self.global();
        let generation = evaluated
            .as_ref()
            .map_or_else(|_| self.session.generation(), |value| value.generation);
        let global = evaluated.map(|value| value.value);
        let server = global.map(ServerCapabilities::from_grants);
        AccountCapabilityView {
            generation,
            global,
            server,
        }
    }
}
