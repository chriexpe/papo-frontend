//! Reference transfers inside existing FULL draft/outbox/expression transactions; no separate queue or byte store.

use super::{Origin, persistence};
use crate::{AccountId, OutgoingAttachment, OutgoingError, Uuid};
use rusqlite::{Transaction, params};

pub(super) fn add(
    tx: &Transaction<'_>,
    origin: &Origin,
    kind: &str,
    owner: Uuid,
) -> Result<(), OutgoingError> {
    persistence::install(tx, origin)?;
    tx.execute(
        "INSERT OR IGNORE INTO expression_media_refs(server_id,user_id,gif_id,kind,owner)
         VALUES(?1,?2,?3,?4,?5)",
        params![
            origin.account.server().as_bytes(),
            origin.account.user().as_bytes(),
            origin.gif.id.as_bytes(),
            kind,
            owner.as_bytes()
        ],
    )?;
    Ok(())
}

/// Replaces one actual draft/operation owner's refs atomically with that owner's payload.
pub(crate) fn retain_owner(
    tx: &Transaction<'_>,
    account: AccountId,
    kind: &str,
    owner: Uuid,
    attachments: &[OutgoingAttachment],
) -> Result<(), OutgoingError> {
    let previous = held(tx, account, kind, owner)?;
    delete_refs(tx, account, kind, owner)?;
    for attachment in attachments {
        if let Some(origin) = attachment.owned_gif_origin() {
            if origin.account != account {
                return Err(OutgoingError::NotFound);
            }
            add(tx, origin, kind, owner)?;
        }
    }
    collect_rows(tx, account, previous)
}

fn held(
    tx: &Transaction<'_>,
    account: AccountId,
    kind: &str,
    owner: Uuid,
) -> Result<Vec<Vec<u8>>, OutgoingError> {
    Ok(tx.prepare(
        "SELECT gif_id FROM expression_media_refs WHERE server_id=?1 AND user_id=?2 AND kind=?3 AND owner=?4"
    )?.query_map(params![account.server().as_bytes(), account.user().as_bytes(), kind, owner.as_bytes()],
        |row| row.get(0))?.collect::<Result<_, _>>()?)
}

fn delete_refs(
    tx: &Transaction<'_>,
    account: AccountId,
    kind: &str,
    owner: Uuid,
) -> Result<(), OutgoingError> {
    tx.execute(
        "DELETE FROM expression_media_refs WHERE server_id=?1 AND user_id=?2 AND kind=?3 AND owner=?4",
        params![account.server().as_bytes(), account.user().as_bytes(), kind, owner.as_bytes()],
    )?;
    Ok(())
}

fn collect_rows(
    tx: &Transaction<'_>,
    account: AccountId,
    ids: Vec<Vec<u8>>,
) -> Result<(), OutgoingError> {
    for id in ids {
        tx.execute(
            "DELETE FROM expression_media WHERE server_id=?1 AND user_id=?2 AND id=?3
             AND NOT EXISTS(SELECT 1 FROM expression_media_refs
                 WHERE server_id=?1 AND user_id=?2 AND gif_id=?3)",
            params![account.server().as_bytes(), account.user().as_bytes(), id],
        )?;
    }
    Ok(())
}

pub(crate) fn release_owner(
    tx: &Transaction<'_>,
    account: AccountId,
    kind: &str,
    owner: Uuid,
) -> Result<(), OutgoingError> {
    let ids = held(tx, account, kind, owner)?;
    delete_refs(tx, account, kind, owner)?;
    collect_rows(tx, account, ids)
}

/// Records each selected owned GIF only in the existing confirmed-send commit.
pub(crate) fn confirm(
    tx: &Transaction<'_>,
    account: AccountId,
    attachments: &[OutgoingAttachment],
) -> Result<(), OutgoingError> {
    for attachment in attachments {
        let Some(origin) = attachment.owned_gif_origin() else {
            continue;
        };
        if origin.account != account {
            return Err(OutgoingError::InvalidData);
        }
        add(tx, origin, "recent", origin.gif.id)?;
        let order = super::super::persistence::next_order(tx, "expression_recent")?;
        tx.execute(
            "INSERT INTO expression_recent(server_id,user_id,kind,id,payload,used_order)
             VALUES(?1,?2,'owned_gif',?3,?4,?5)
             ON CONFLICT(server_id,user_id,kind,id)
             DO UPDATE SET payload=excluded.payload,used_order=excluded.used_order",
            params![
                account.server().as_bytes(),
                account.user().as_bytes(),
                origin.gif.id.to_string(),
                serde_json::to_vec(&origin.gif).map_err(|_| OutgoingError::InvalidData)?,
                order
            ],
        )?;
    }
    trim_recents(tx, account)
}

/// The existing 64-entry history is combined across provider and owned identities.
pub(crate) fn trim_recents(tx: &Transaction<'_>, account: AccountId) -> Result<(), OutgoingError> {
    let retired: Vec<(i64, String, String)> = tx
        .prepare(
            "SELECT rowid,kind,id FROM expression_recent WHERE server_id=?1 AND user_id=?2
         ORDER BY used_order DESC LIMIT -1 OFFSET 64",
        )?
        .query_map(
            params![account.server().as_bytes(), account.user().as_bytes()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?
        .collect::<Result<_, _>>()?;
    for (row, kind, id) in retired {
        tx.execute("DELETE FROM expression_recent WHERE rowid=?1", [row])?;
        if kind == "owned_gif" {
            let id = Uuid::parse_str(&id).map_err(|_| OutgoingError::InvalidData)?;
            release_owner(tx, account, "recent", id)?;
        }
    }
    Ok(())
}
