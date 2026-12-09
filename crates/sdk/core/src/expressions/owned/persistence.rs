//! FULL owned-GIF metadata and indexed CAS references; byte acquisition and outgoing transitions live elsewhere.

use super::{MAX_OWNED_GIF_FAVORITES, Origin, OwnedGif, OwnedGifError};
use crate::{AccountId, MediaError, OutgoingError, Registry, Uuid};
use rusqlite::{OptionalExtension, Transaction, params};

pub(super) fn decode(
    account: AccountId,
    id: Uuid,
    digest: &[u8],
    payload: &[u8],
) -> Result<Origin, OutgoingError> {
    let origin: Origin = serde_json::from_slice(payload).map_err(|_| OutgoingError::InvalidData)?;
    if origin.account != account
        || origin.gif.id != id
        || origin.digest.as_slice() != digest
        || origin.gif.id.is_nil()
        || super::check_size(origin.gif.size_bytes).is_err()
        || origin.gif.width == 0
        || origin.gif.height == 0
        || origin.gif.title.len() > 4096
    {
        return Err(OutgoingError::InvalidData);
    }
    Ok(origin)
}

pub(super) fn origin_in_tx(
    tx: &Transaction<'_>,
    account: AccountId,
    id: Uuid,
) -> Result<Option<Origin>, OutgoingError> {
    let row: Option<(Vec<u8>, Vec<u8>)> = tx
        .query_row(
            "SELECT digest,payload FROM expression_media
         WHERE server_id=?1 AND user_id=?2 AND id=?3",
            params![
                account.server().as_bytes(),
                account.user().as_bytes(),
                id.as_bytes()
            ],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    row.map(|(digest, payload)| decode(account, id, &digest, &payload))
        .transpose()
}

pub(crate) async fn load_origin(
    registry: &Registry,
    account: AccountId,
    id: Uuid,
) -> Result<Option<Origin>, OutgoingError> {
    registry
        .readers
        .query(registry.path.clone(), move |tx| {
            let held: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM expression_media_refs
             WHERE server_id=?1 AND user_id=?2 AND gif_id=?3)",
                params![
                    account.server().as_bytes(),
                    account.user().as_bytes(),
                    id.as_bytes()
                ],
                |row| row.get(0),
            )?;
            Ok(if held {
                origin_in_tx(tx, account, id)
            } else {
                Ok(None)
            })
        })
        .await?
}

/// Reads only this bounded candidate batch; a durable query failure never permits unlink.
pub(crate) async fn protected(
    registry: &Registry,
    digests: Vec<[u8; 32]>,
) -> Result<Vec<[u8; 32]>, MediaError> {
    Ok(registry
        .readers
        .query(registry.path.clone(), move |tx| {
            let mut query = tx.prepare(
                "SELECT EXISTS(SELECT 1 FROM expression_media m
             JOIN expression_media_refs r ON r.server_id=m.server_id
             AND r.user_id=m.user_id AND r.gif_id=m.id WHERE m.digest=?1)",
            )?;
            let mut retained = Vec::new();
            for digest in digests {
                if query.query_row([digest.as_slice()], |row| row.get::<_, bool>(0))? {
                    retained.push(digest);
                }
            }
            Ok(retained)
        })
        .await?)
}

pub(super) fn install(tx: &Transaction<'_>, origin: &Origin) -> Result<(), OutgoingError> {
    if origin
        .captured_session
        .as_ref()
        .is_some_and(tokio_util::sync::CancellationToken::is_cancelled)
    {
        return Err(crate::ClientError::Closed.into());
    }
    if let Some(existing) = origin_in_tx(tx, origin.account, origin.gif.id)? {
        return if origin.matches(&existing) {
            Ok(())
        } else {
            Err(OutgoingError::InvalidData)
        };
    }
    // Only a captured SDK source can restore a row after its last durable owner was removed.
    // Deserialized metadata has no live capture and cannot turn a digest into authority.
    if origin.pin.is_none() || origin.captured_session.is_none() {
        return Err(OutgoingError::NotFound);
    }
    tx.execute(
        "INSERT INTO expression_media(server_id,user_id,id,digest,payload) VALUES(?1,?2,?3,?4,?5)",
        params![
            origin.account.server().as_bytes(),
            origin.account.user().as_bytes(),
            origin.gif.id.as_bytes(),
            origin.digest.as_slice(),
            serde_json::to_vec(origin).map_err(|_| OutgoingError::InvalidData)?
        ],
    )?;
    Ok(())
}

pub(super) fn existing_digest(
    tx: &Transaction<'_>,
    account: AccountId,
    digest: &[u8; 32],
) -> Result<Option<Origin>, OutgoingError> {
    let id: Option<Vec<u8>> = tx.query_row(
        "SELECT m.id FROM expression_media m WHERE m.server_id=?1 AND m.user_id=?2 AND m.digest=?3
         AND EXISTS(SELECT 1 FROM expression_media_refs r WHERE r.server_id=m.server_id
             AND r.user_id=m.user_id AND r.gif_id=m.id)
         ORDER BY EXISTS(SELECT 1 FROM expression_media_refs r WHERE r.server_id=m.server_id
             AND r.user_id=m.user_id AND r.gif_id=m.id AND r.kind='favorite') DESC,m.id
         LIMIT 1",
        params![account.server().as_bytes(), account.user().as_bytes(), digest.as_slice()],
        |row| row.get(0),
    ).optional()?;
    id.map(|id| {
        Uuid::from_slice(&id)
            .map_err(|_| OutgoingError::InvalidData)
            .and_then(|id| origin_in_tx(tx, account, id)?.ok_or(OutgoingError::InvalidData))
    })
    .transpose()
}

pub(super) fn favorite(
    tx: &Transaction<'_>,
    origin: &Origin,
    favorite: bool,
) -> Result<OwnedGif, OwnedGifError> {
    let account = origin.account;
    let id = origin.gif.id.to_string();
    if favorite {
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM expression_favorites
             WHERE server_id=?1 AND user_id=?2 AND kind='owned_gif' AND id=?3)",
            params![account.server().as_bytes(), account.user().as_bytes(), id],
            |row| row.get(0),
        )?;
        let count: i64 = tx.query_row(
            "SELECT count(*) FROM expression_favorites
             WHERE server_id=?1 AND user_id=?2 AND kind='owned_gif'",
            params![account.server().as_bytes(), account.user().as_bytes()],
            |row| row.get(0),
        )?;
        if !exists
            && usize::try_from(count).map_err(|_| OutgoingError::InvalidData)?
                >= MAX_OWNED_GIF_FAVORITES
        {
            return Err(OwnedGifError::FavoriteLimit);
        }
        install(tx, origin)?;
        let order = super::super::persistence::next_order(tx, "expression_favorites")?;
        tx.execute(
            "INSERT INTO expression_favorites(server_id,user_id,kind,id,payload,used_order)
             VALUES(?1,?2,'owned_gif',?3,?4,?5)
             ON CONFLICT(server_id,user_id,kind,id) DO UPDATE SET used_order=excluded.used_order",
            params![
                account.server().as_bytes(),
                account.user().as_bytes(),
                id,
                serde_json::to_vec(&origin.gif).map_err(|_| OutgoingError::InvalidData)?,
                order
            ],
        )?;
        super::references::add(tx, origin, "favorite", origin.gif.id)?;
    } else {
        tx.execute(
            "DELETE FROM expression_favorites WHERE server_id=?1 AND user_id=?2
             AND kind='owned_gif' AND id=?3",
            params![account.server().as_bytes(), account.user().as_bytes(), id],
        )?;
        super::references::release_owner(tx, account, "favorite", origin.gif.id)?;
    }
    Ok(origin.gif.clone())
}

/// The existing journal's `MediaRefs` step calls this while the stopped account holds media exclusion.
pub(crate) async fn remove_account_refs(
    registry: &Registry,
    account: AccountId,
) -> Result<(), MediaError> {
    loop {
        let changed = registry.writer.write(move |tx| -> Result<usize, MediaError> {
            Ok(tx.execute(
                "DELETE FROM expression_media_refs WHERE rowid IN
                 (SELECT rowid FROM expression_media_refs WHERE server_id=?1 AND user_id=?2 LIMIT 100)",
                params![account.server().as_bytes(), account.user().as_bytes()])?)
        }).await?;
        if changed == 0 {
            break;
        }
    }
    Ok(())
}

pub(crate) async fn remove_account_batch(
    registry: &Registry,
    account: AccountId,
) -> Result<Vec<[u8; 32]>, MediaError> {
    registry
        .writer
        .write(move |tx| -> Result<Vec<[u8; 32]>, MediaError> {
            let rows: Vec<(i64, Vec<u8>)> = tx.prepare(
            "SELECT rowid,digest FROM expression_media WHERE server_id=?1 AND user_id=?2 LIMIT 100"
        )?.query_map(params![account.server().as_bytes(), account.user().as_bytes()],
            |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_, _>>()?;
            let mut digests = Vec::with_capacity(rows.len());
            for (row, digest) in rows {
                tx.execute("DELETE FROM expression_media WHERE rowid=?1", [row])?;
                digests.push(digest.try_into().map_err(|_| MediaError::InvalidData)?);
            }
            Ok(digests)
        })
        .await
}
