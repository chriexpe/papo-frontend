//! Durable navigation preference translation; resolving current access and rendering stay with the host.

use crate::{
    client::FfiClient,
    error::FfiError,
    identity::{FfiAccountId, parse_server, parse_uuid},
};
use papo_sdk_ui::sdk;

#[derive(Clone, uniffi::Record)]
pub struct FfiLastConversation {
    pub account: FfiAccountId,
    pub channel_id: String,
}
#[derive(Clone, uniffi::Enum)]
pub enum FfiLastPlace {
    Server {
        server_id: String,
    },
    Direct {
        conversation: Option<FfiLastConversation>,
    },
    Unsupported,
}
#[derive(Clone, uniffi::Record)]
pub struct FfiRememberedPlace {
    pub place: Option<FfiLastPlace>,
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
    pub async fn remember_place(&self, place: FfiLastPlace) -> Result<(), FfiError> {
        Ok(self.handle.remember_place(place.try_into()?).await?)
    }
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
