//! Durable navigation preference translation; resolving current access and rendering stay with the host.

use crate::{
    client::FfiClient,
    error::FfiError,
    identity::{FfiAccountId, parse_server, parse_uuid},
};
use papo_sdk_ui::sdk;

/// Remembered backend channel with its full server/account identity.
#[derive(Clone, uniffi::Record)]
pub struct FfiLastConversation {
    /// Account that owns the channel preference.
    pub account: FfiAccountId,
    /// Backend channel UUID; current existence/access must be resolved before rendering.
    pub channel_id: String,
}
/// Durable navigation choice, independent of currently visible account selection.
#[derive(Clone, uniffi::Enum)]
pub enum FfiLastPlace {
    /// A saved server whose displayed account supplies the remembered channel.
    Server {
        /// Stable registry server UUID.
        server_id: String,
    },
    /// Direct conversations, optionally with one conversation open.
    Direct {
        /// None represents the Direct list or a conversation whose account was removed.
        conversation: Option<FfiLastConversation>,
    },
    /// A newer preference variant that this binding cannot write back.
    Unsupported,
}
/// Durable navigation preferences after filtering records hidden for account/server removal.
#[derive(Clone, uniffi::Record)]
pub struct FfiRememberedPlace {
    /// Last location, or none before a choice was saved or after its owner was removed.
    pub place: Option<FfiLastPlace>,
    /// Each visible account's last channel, ordered by server and account.
    pub channels: Vec<FfiLastConversation>,
}
impl TryFrom<FfiLastPlace> for sdk::LastPlace {
    type Error = FfiError;
    fn try_from(value: FfiLastPlace) -> Result<Self, Self::Error> {
        Ok(match value {
            FfiLastPlace::Server { server_id } => Self::Server(parse_server(&server_id)?),
            FfiLastPlace::Direct { conversation } => Self::Direct {
                conversation: conversation
                    .map(|value| {
                        Ok::<_, FfiError>(sdk::LastConversation::new(
                            value.account.try_into()?,
                            parse_uuid(&value.channel_id)?,
                        ))
                    })
                    .transpose()?,
            },
            FfiLastPlace::Unsupported => return Err(FfiError::Unsupported),
        })
    }
}
impl From<sdk::LastPlace> for FfiLastPlace {
    fn from(value: sdk::LastPlace) -> Self {
        match value {
            sdk::LastPlace::Server(id) => Self::Server {
                server_id: id.to_string(),
            },
            sdk::LastPlace::Direct { conversation } => Self::Direct {
                conversation: conversation.map(|value| FfiLastConversation {
                    account: value.account.into(),
                    channel_id: value.channel.to_string(),
                }),
            },
            _ => Self::Unsupported,
        }
    }
}
#[uniffi::export]
impl FfiClient {
    /// Await each navigation write before the next; the last acknowledged call wins.
    ///
    /// # Errors
    /// Returns invalid identities/unsupported variants, invisible owners, lifecycle or storage failures.
    pub async fn remember_place(&self, place: FfiLastPlace) -> Result<(), FfiError> {
        Ok(self.handle.remember_place(place.try_into()?).await?)
    }
    /// Saves an account's channel and its server as the current place in one FULL state commit.
    ///
    /// # Errors
    /// Returns invalid identities, an absent/removing account, lifecycle or storage failures.
    pub async fn remember_channel(
        &self,
        account: FfiAccountId,
        channel_id: String,
    ) -> Result<(), FfiError> {
        Ok(self
            .handle
            .remember_channel(account.try_into()?, parse_uuid(&channel_id)?)
            .await?)
    }
    /// Reads remembered preferences without navigating or asserting current channel access.
    ///
    /// # Errors
    /// Preserves lifecycle, read-worker, malformed-record and durable-storage failures.
    pub async fn remembered_place(&self) -> Result<FfiRememberedPlace, FfiError> {
        let value = self.handle.remembered_place().await?;
        Ok(FfiRememberedPlace {
            place: value.place.map(Into::into),
            channels: value
                .channels
                .into_iter()
                .map(|value| FfiLastConversation {
                    account: value.account.into(),
                    channel_id: value.channel.to_string(),
                })
                .collect(),
        })
    }
}
