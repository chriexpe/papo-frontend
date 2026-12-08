//! The production connector: admission of the generation's shared cookie jar, the gateway
//! handshake, and the account socket that carries voice and typing beside gateway reads.
//! Reconnect policy and generation fencing belong to the driver.

use super::{IoFuture, Recovery, Socket};
use crate::{ClientError, ClientHandle, Generated, generation::Epoch, session::SessionInner};
use papo_api::gateway::{Event, Gateway};
use std::sync::Arc;

struct AccountSocket {
    gateway: Gateway,
    /// Where each acknowledged heartbeat's round trip is published.
    round_trip: Arc<crate::observable::StateCell<Option<crate::RoundTrip>>>,
    resources: crate::reconcile::ResourceConnection,
    typing: tokio::sync::watch::Receiver<Option<Generated<(papo_api::Uuid, tokio::time::Instant)>>>,
    voice: crate::calls::VoiceCommandReceiver,
    voice_closed: bool,
    calls: Arc<crate::calls::SessionCalls>,
    generation: crate::Generation,
    prefer_read: bool,
}
impl AccountSocket {
    async fn send_voice_item(
        &mut self,
        item: Option<crate::calls::QueuedVoiceCommand>,
    ) -> Result<(), ClientError> {
        let Some(item) = item else {
            self.voice_closed = true;
            return Ok(());
        };
        if self.calls.should_send(&item, self.generation) {
            self.gateway.send(&item.command).await?;
        }
        Ok(())
    }

    /// Publishes the round trip the event read completed, if it completed one, and
    /// passes the event on unchanged.
    fn measured(&mut self, event: Option<Event>) -> Option<Event> {
        publish_round_trip(
            &self.round_trip,
            self.generation,
            self.gateway.take_round_trip(),
        );
        event
    }

    async fn send_typing_if_fresh(&mut self) -> Result<(), ClientError> {
        let command = self.typing.borrow_and_update().clone();
        if let Some(command) = command
            && command.generation == self.generation
            && command.value.1.elapsed() < std::time::Duration::from_secs(10)
        {
            self.gateway
                .send(&papo_api::gateway::Command::Typing {
                    channel_id: command.value.0.to_string(),
                })
                .await?;
        }
        Ok(())
    }
}
/// Publishes `measured`, a round trip the socket just completed, if any.
pub(super) fn publish_round_trip(
    cell: &crate::observable::StateCell<Option<crate::RoundTrip>>,
    generation: crate::Generation,
    measured: Option<std::time::Duration>,
) {
    if let Some(round_trip) = measured {
        cell.send_replace(Some(crate::RoundTrip {
            generation,
            round_trip,
        }));
    }
}
impl Socket for AccountSocket {
    fn next(&mut self) -> IoFuture<'_, Option<Event>> {
        Box::pin(async {
            loop {
                if self.prefer_read {
                    tokio::select! {
                        biased;
                        result = self.gateway.next() => {
                            self.prefer_read = false;
                            return Ok(self.measured(result?));
                        }
                        item = self.voice.recv(), if !self.voice_closed => {
                            self.send_voice_item(item).await?;
                            self.prefer_read = true;
                        }
                        changed = self.typing.changed() => {
                            if changed.is_err() { return Err(ClientError::Closed); }
                            self.send_typing_if_fresh().await?;
                        }
                    }
                } else {
                    tokio::select! {
                        biased;
                        item = self.voice.recv(), if !self.voice_closed => {
                            self.send_voice_item(item).await?;
                            self.prefer_read = true;
                        }
                        result = self.gateway.next() => {
                            self.prefer_read = false;
                            return Ok(self.measured(result?));
                        }
                        changed = self.typing.changed() => {
                            if changed.is_err() { return Err(ClientError::Closed); }
                            self.send_typing_if_fresh().await?;
                        }
                    }
                }
            }
        })
    }
    fn resources(&self) -> Option<crate::reconcile::ResourceConnection> {
        Some(self.resources.clone())
    }
}

pub(super) struct ApiConnector(pub(super) ClientHandle);
impl super::Connector for ApiConnector {
    fn connect<'a>(
        &'a self,
        session: &'a Arc<SessionInner>,
        epoch: &'a Epoch,
    ) -> IoFuture<'a, Box<dyn Socket>> {
        Box::pin(async move {
            // The generation's shared jar, renewed first if its cookie cannot be presented.
            let owner = crate::Session {
                inner: Arc::clone(session),
                client: self.0.clone(),
            };
            let rest = crate::scoped_request::authenticated(&owner, epoch).await?;
            if !session
                .private_ready
                .load(std::sync::atomic::Ordering::Acquire)
            {
                // The driver is the sole initializer for restored sessions. Hydrate once,
                // after whoami, before handing a Session or cached projections to any caller.
                crate::reading::catch_up_sync::hydrate_from_storage(&self.0, session).await?;
                session.epochs.apply(epoch.generation, || {
                    self.0.inner.pool.admit_private(session);
                    session.auth.send_replace(crate::AuthState::Ready);
                })?;
                crate::outgoing::dispatch::start(owner);
            }
            let cache = self.0.inner.caches.for_reconcile(session.account).await?;
            session.epochs.validate(epoch.generation)?;
            let gateway =
                tokio::time::timeout(self.0.inner.config.request_timeout, Gateway::connect(&rest))
                    .await
                    .map_err(|_| ClientError::Timeout)??;
            session.epochs.validate(epoch.generation)?;
            let voice = session.calls.attach_socket(epoch.generation);
            Ok(Box::new(AccountSocket {
                gateway,
                round_trip: Arc::clone(&session.round_trip),
                typing: session.typing_command.subscribe(),
                voice,
                voice_closed: false,
                calls: Arc::clone(&session.calls),
                generation: epoch.generation,
                prefer_read: true,
                resources: crate::reconcile::ResourceConnection {
                    client: self.0.clone(),
                    rest,
                    cache,
                },
            }) as Box<dyn Socket>)
        })
    }
    fn recover<'a>(
        &'a self,
        session: &'a Arc<SessionInner>,
        seen: u64,
        _refusal: ClientError,
    ) -> Recovery<'a> {
        Box::pin(async move {
            let session = crate::Session {
                inner: Arc::clone(session),
                client: self.0.clone(),
            };
            let trigger = crate::auth::renewal::Trigger::Rejected { seen };
            match crate::auth::renewal::renew(&session, trigger).await {
                // Renewed, or shared another renewal; unless that one was refused.
                Ok(()) => session.inner.credentials.renewal.refusal(),
                Err(error) => Some(error),
            }
        })
    }
}
