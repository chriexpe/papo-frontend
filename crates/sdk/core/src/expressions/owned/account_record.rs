//! The private provenance record's account encoding; this does not add public identity serde.

use crate::{AccountId, ServerId, Uuid};
use serde::{Deserialize, Deserializer, Serializer, ser::SerializeStruct};

pub(super) fn serialize<S: Serializer>(
    account: &AccountId,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let mut record = serializer.serialize_struct("OwnedGifAccount", 2)?;
    record.serialize_field("server", &account.server().to_string())?;
    record.serialize_field("user", &account.user())?;
    record.end()
}

pub(super) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<AccountId, D::Error> {
    #[derive(Deserialize)]
    struct SavedAccount {
        server: String,
        user: Uuid,
    }

    let saved = SavedAccount::deserialize(deserializer)?;
    let server = ServerId::parse(&saved.server).map_err(serde::de::Error::custom)?;
    Ok(AccountId::new(server, saved.user))
}
