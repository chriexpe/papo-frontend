//! Where the person last was in a client, so a relaunch opens there again:
//! a server or Direct (with the conversation open in it), and each
//! account's last channel. The account per server is the registry's active
//! account, which this module leaves alone.
//!
//! Owns these durable records and their reads. Every record belongs to a
//! saved server or account: account removal clears its own (`removal`'s
//! state step), and foreign keys cascade when rows are deleted. Reads skip
//! what is hidden for removal. Navigation, and falling back when a
//! remembered channel or conversation no longer exists on the server, are
//! the client's.
//!
//! Writes are FULL commits on the registry writer and take no client lock:
//! the visibility check and the write share one transaction, so a write
//! racing a removal either lands before the account is hidden (and goes
//! with it) or is refused.

use papo_api::Uuid;
use rusqlite::{OptionalExtension, params};
use std::sync::Arc;

use crate::registry::{visible_account, visible_server};
use crate::{
    AccountId, ClientError, ClientHandle, Registry, ServerAddress, ServerId, StorageError,
};

/// Where the person last was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LastPlace {
    /// A server; its channel is the shown account's [`LastChannel`].
    Server(ServerId),
    /// Direct, with the conversation open in it, if one was.
    Direct {
        /// The conversation open in Direct; none when Direct showed its
        /// list, or once the conversation's account was removed.
        conversation: Option<LastConversation>,
    },
}

/// A direct conversation: the account it belongs to and its channel. Direct
/// lists every server's shown account, so it may be on any saved server;
/// the client checks the account is still one it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LastConversation {
    /// The signed-in account the conversation belongs to.
    pub account: AccountId,
    /// The conversation's backend channel.
    pub channel: Uuid,
}

impl LastConversation {
    /// The conversation `channel` of `account`.
    #[must_use]
    pub fn new(account: AccountId, channel: Uuid) -> LastConversation {
        LastConversation { account, channel }
    }
}

/// The channel an account last showed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LastChannel {
    /// The account that showed it.
    pub account: AccountId,
    /// The channel's backend id.
    pub channel: Uuid,
}

impl LastChannel {
    /// `channel`, which `account` last showed.
    #[must_use]
    pub fn new(account: AccountId, channel: Uuid) -> LastChannel {
        LastChannel { account, channel }
    }
}

/// What was remembered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct RememberedPlace {
    /// None before anything was remembered, or once the place's server was
    /// removed or hidden.
    pub place: Option<LastPlace>,
    /// Each visible account's last channel, in server then account order.
    pub channels: Vec<LastChannel>,
}

impl RememberedPlace {
    /// The channel `account` last showed, if one was remembered.
    #[must_use]
    pub fn channel_for(&self, account: AccountId) -> Option<Uuid> {
        self.channels
            .iter()
            .find(|last| last.account == account)
            .map(|last| last.channel)
    }
}

impl Registry {
    /// Remembers `place`, replacing the last one.
    ///
    /// # Errors
    /// Returns `NotFound` when the place's server or account is not visible,
    /// or a storage failure.
    pub async fn remember_place(&self, place: LastPlace) -> Result<(), StorageError> {
        self.writer
            .write(move |tx| {
                match place {
                    LastPlace::Server(server) => visible_server(tx, server)?,
                    LastPlace::Direct {
                        conversation: Some(conversation),
                    } => visible_account(tx, conversation.account)?,
                    LastPlace::Direct { conversation: None } => {}
                }
                write_place(tx, place)
            })
            .await
    }

    /// Remembers `channel` as `account`'s last, and its server as the last
    /// place, in one commit: showing a channel is being on its server.
    ///
    /// # Errors
    /// Returns `NotFound` when the account is not visible, or a storage
    /// failure.
    pub async fn remember_channel(
        &self,
        account: AccountId,
        channel: Uuid,
    ) -> Result<(), StorageError> {
        self.writer
            .write(move |tx| {
                visible_account(tx, account)?;
                tx.execute(
                    "INSERT OR REPLACE INTO last_channels(server_id,user_id,channel_id) VALUES(?1,?2,?3)",
                    params![
                        account.server().as_bytes(),
                        account.user().as_bytes(),
                        channel.as_bytes(),
                    ],
                )?;
                write_place(tx, LastPlace::Server(account.server()))
            })
            .await
    }

    /// What was remembered, without what is hidden for removal.
    ///
    /// # Errors
    /// Returns a storage/read-worker failure or malformed durable records.
    pub async fn remembered_place(&self) -> Result<RememberedPlace, StorageError> {
        let lease = Arc::clone(&self.lease);
        Ok(self
            .readers
            .query(self.path.clone(), move |tx| {
                let _lease = lease;
                Ok(RememberedPlace {
                    place: read_place(tx)?,
                    channels: read_channels(tx)?,
                })
            })
            .await?)
    }
}

/// Replaces the last place with `place`, already checked visible.
fn write_place(tx: &rusqlite::Transaction<'_>, place: LastPlace) -> Result<(), StorageError> {
    let (server, conversation) = match place {
        LastPlace::Server(server) => (Some(server), None),
        LastPlace::Direct { conversation } => (None, conversation),
    };
    tx.execute(
        "INSERT OR REPLACE INTO last_place(singleton,server_id,direct_server_id,direct_user_id,direct_channel_id) VALUES(1,?1,?2,?3,?4)",
        params![
            server.map(|server| server.as_bytes().to_vec()),
            conversation.map(|c| c.account.server().as_bytes().to_vec()),
            conversation.map(|c| c.account.user().as_bytes().to_vec()),
            conversation.map(|c| c.channel.as_bytes().to_vec()),
        ],
    )?;
    Ok(())
}

/// The last place: a server while it is visible; Direct, with its
/// conversation while that account is visible, else its list.
fn read_place(tx: &rusqlite::Transaction<'_>) -> rusqlite::Result<Option<LastPlace>> {
    let kind: Option<(bool, bool)> = tx
        .query_row(
            "SELECT server_id IS NOT NULL,direct_channel_id IS NOT NULL FROM last_place WHERE singleton=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((on_server, has_conversation)) = kind else {
        return Ok(None);
    };
    if on_server {
        return tx
            .query_row(
                "SELECT s.canonical_address,s.id FROM last_place l JOIN servers s ON s.id=l.server_id WHERE s.hidden=0",
                [],
                |row| server_id(&row.get::<_, String>(0)?, &row.get::<_, Vec<u8>>(1)?),
            )
            .optional()
            .map(|server| server.map(LastPlace::Server));
    }
    let conversation = if has_conversation {
        tx.query_row(
            "SELECT s.canonical_address,s.id,l.direct_user_id,l.direct_channel_id FROM last_place l JOIN accounts a ON a.server_id=l.direct_server_id AND a.user_id=l.direct_user_id JOIN servers s ON s.id=a.server_id WHERE a.hidden=0 AND s.hidden=0",
            [],
            |row| {
                let server = server_id(&row.get::<_, String>(0)?, &row.get::<_, Vec<u8>>(1)?)?;
                let account = AccountId::new(server, uuid(&row.get::<_, Vec<u8>>(2)?)?);
                Ok(LastConversation::new(account, uuid(&row.get::<_, Vec<u8>>(3)?)?))
            },
        )
        .optional()?
    } else {
        None
    };
    Ok(Some(LastPlace::Direct { conversation }))
}

/// Each visible account's last channel, in server then account order.
fn read_channels(tx: &rusqlite::Transaction<'_>) -> rusqlite::Result<Vec<LastChannel>> {
    tx.prepare(
        "SELECT s.canonical_address,s.id,l.user_id,l.channel_id FROM last_channels l JOIN accounts a ON a.server_id=l.server_id AND a.user_id=l.user_id JOIN servers s ON s.id=a.server_id WHERE a.hidden=0 AND s.hidden=0 ORDER BY s.position,a.position,a.user_id",
    )?
    .query_map([], |row| {
        let server = server_id(&row.get::<_, String>(0)?, &row.get::<_, Vec<u8>>(1)?)?;
        Ok(LastChannel::new(
            AccountId::new(server, uuid(&row.get::<_, Vec<u8>>(2)?)?),
            uuid(&row.get::<_, Vec<u8>>(3)?)?,
        ))
    })?
    .collect()
}

/// A saved server's id, from its canonical address (an id is never read
/// back as bytes alone); the stored id must match it.
fn server_id(address: &str, stored: &[u8]) -> rusqlite::Result<ServerId> {
    let address = ServerAddress::parse(address).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let id = address.id();
    if stored != id.as_bytes() {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(id)
}

fn uuid(bytes: &[u8]) -> rusqlite::Result<Uuid> {
    Uuid::from_slice(bytes).map_err(|_| rusqlite::Error::InvalidQuery)
}

impl ClientHandle {
    /// Remembers where the person is now (Direct, or a server shown without
    /// a channel), for the next launch. A channel shown is
    /// [`ClientHandle::remember_channel`]. The last call acknowledged wins,
    /// so a client awaits each before sending the next.
    ///
    /// # Errors
    /// Returns `Storage(NotFound)` when the place's server or account is not
    /// visible (removed since), `Closed` after shutdown, or a durable commit
    /// failure.
    pub async fn remember_place(&self, place: LastPlace) -> Result<(), ClientError> {
        let this = self.clone();
        self.dispatch(async move { Ok(this.inner.registry.remember_place(place).await?) })
            .await
    }

    /// Remembers `channel` as the channel `account` last showed, and its
    /// server as the last place, in one commit. The last call acknowledged
    /// wins, so a client awaits each before sending the next.
    ///
    /// # Errors
    /// Returns `Storage(NotFound)` when the account is not visible (removed
    /// since), `Closed` after shutdown, or a durable commit failure.
    pub async fn remember_channel(
        &self,
        account: AccountId,
        channel: Uuid,
    ) -> Result<(), ClientError> {
        let this = self.clone();
        self.dispatch(async move {
            Ok(this
                .inner
                .registry
                .remember_channel(account, channel)
                .await?)
        })
        .await
    }

    /// What was remembered, for opening there at launch.
    ///
    /// # Errors
    /// Returns `Closed` after shutdown, or a storage failure.
    pub async fn remembered_place(&self) -> Result<RememberedPlace, ClientError> {
        let this = self.clone();
        self.dispatch(async move { Ok(this.inner.registry.remembered_place().await?) })
            .await
    }
}

#[cfg(test)]
#[path = "last_place_tests.rs"]
mod tests;
