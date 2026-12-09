//! Durable channel draft persistence; outgoing operations and attachment I/O live elsewhere.

use super::persistence::{decode, encode, visible};
use super::{
    AccountId, Arc, Draft, DraftBody, EnqueueSource, OutgoingError, OutgoingService, Uuid, files,
};
use crate::{Registry, Session, UnixMicros};
use rusqlite::{OptionalExtension, Transaction, params};
use std::sync::atomic::Ordering;

const DRAFT_SELECT_SQL: &str = "
    SELECT revision, body, updated_at_us, files
    FROM drafts
    WHERE server_id = ?1 AND user_id = ?2 AND channel_id = ?3";

const DRAFT_REVISION_SQL: &str = "
    SELECT revision
    FROM drafts
    WHERE server_id = ?1 AND user_id = ?2 AND channel_id = ?3";

const DRAFT_UPSERT_SQL: &str = "
    INSERT INTO drafts (
        server_id, user_id, channel_id, text, mentions, updated_at_us, body, revision, files
    )
    VALUES (?1, ?2, ?3, '', x'', ?4, ?5, ?6, ?7)
    ON CONFLICT (server_id, user_id, channel_id) DO UPDATE SET
        body = excluded.body,
        files = excluded.files,
        revision = excluded.revision,
        updated_at_us = excluded.updated_at_us";

const DRAFT_CLEAR_CAPTURED_SQL: &str = "
    UPDATE drafts
    SET body = NULL, files = NULL, text = '', mentions = x'', reply_to = NULL,
        revision = revision + 1
    WHERE server_id = ?1
      AND user_id = ?2
      AND (channel_id, revision) IN (
          SELECT channel_id, draft_revision
          FROM operations
          WHERE local_id = ?3
      )";

impl OutgoingService {
    /// Atomically captures this exact durable draft revision into a new message operation.
    /// The draft remains until Sent; a subsequent edited revision is never cleared by this send.
    /// # Errors
    /// Returns stale draft, invalid payload/dependency, duplicate ID, budget or durable failures.
    pub async fn enqueue_draft(
        &self,
        channel: Uuid,
        local: Uuid,
        revision: u64,
        at: UnixMicros,
    ) -> Result<(), OutgoingError> {
        self.enqueue_source(channel, local, EnqueueSource::Draft { revision }, at, None)
            .await
    }
    /// Restores this account/channel's durable draft, including immutable attachments.
    /// Returned staged attachments remain pinned while a clone is held, even if a newer
    /// autosave replaces the durable draft before this captured composition is sent.
    /// # Errors
    /// Returns account lifecycle or durable state failures.
    pub async fn draft(&self, channel: Uuid) -> Result<Option<Draft>, OutgoingError> {
        self.run(move |this| async move { this.read_draft(channel).await })
            .await
    }
    pub(super) async fn read_draft(&self, channel: Uuid) -> Result<Option<Draft>, OutgoingError> {
        self.ensure().await?;
        let _guard = self.session.inner.outgoing.serial.lock().await;
        let mut draft = self
            .session
            .client
            .inner
            .registry
            .draft_load(self.session.clone(), channel)
            .await?;
        if let Some(draft) = draft.as_mut() {
            for attachment in &mut draft.body.message.attachments {
                *attachment = self.retain_attachment(attachment).await?;
            }
        }
        Ok(draft)
    }
    /// FULL commits a draft and returns its new optimistic revision. Empty bodies clear its content.
    /// `expected` rejects concurrent editors; None explicitly replaces the current revision.
    /// # Errors
    /// Returns stale revision, invalid content or durable/account failures.
    pub async fn save_draft(
        &self,
        channel: Uuid,
        body: DraftBody,
        at: UnixMicros,
        expected: Option<u64>,
    ) -> Result<u64, OutgoingError> {
        self.run(move |this| async move { this.write_draft(channel, body, at, expected).await })
            .await
    }
    pub(super) async fn write_draft(
        &self,
        channel: Uuid,
        body: DraftBody,
        at: UnixMicros,
        expected: Option<u64>,
    ) -> Result<u64, OutgoingError> {
        self.ensure().await?;
        let _guard = self.session.inner.outgoing.serial.lock().await;
        let revision = match self
            .session
            .client
            .inner
            .registry
            .draft_save(self.session.clone(), channel, body, at.0, expected)
            .await
        {
            Ok(revision) => revision,
            Err(error) => {
                let _ = self.collect().await;
                return Err(error);
            }
        };
        if self.collect().await.is_err() {
            self.session
                .inner
                .outgoing
                .initialized
                .store(false, Ordering::Release);
            self.session.inner.outgoing.wake.notify_one();
        }
        Ok(revision)
    }
}

impl Registry {
    pub(super) async fn draft_load(
        &self,
        session: Session,
        channel: Uuid,
    ) -> Result<Option<Draft>, OutgoingError> {
        let lease = Arc::clone(&self.lease);
        let reader_session = session.clone();
        let (draft, refs) = self
            .readers
            .query(self.path.clone(), move |tx| {
                let _lease = lease;
                Ok(load_in_tx(tx, &reader_session, channel))
            })
            .await
            .map_err(OutgoingError::from)??;
        self.verify_staged_files(&session, refs).await?;
        Ok(draft)
    }

    pub(super) async fn draft_save(
        &self,
        session: Session,
        channel: Uuid,
        mut body: DraftBody,
        updated_at_us: i64,
        expected: Option<u64>,
    ) -> Result<u64, OutgoingError> {
        body.message.validate_draft()?;
        session
            .client
            .inner
            .media
            .retain_owned(&session, &mut body.message.attachments)
            .await?;
        let inputs = files::detach_inputs(&mut body.message.attachments, session.account())?;
        let (references, _) = self.prepare_attachments(&session, inputs, channel).await?;
        self.writer
            .write(move |tx| {
                visible(tx, &session)?;
                let account = session.account();
                let current = current_revision(tx, account, channel)?;
                if expected.is_some_and(|want| i64::try_from(want).ok() != Some(current)) {
                    return Err(OutgoingError::StaleDraft);
                }
                let next_revision = current.checked_add(1).ok_or(OutgoingError::InvalidData)?;
                tx.execute(
                    DRAFT_UPSERT_SQL,
                    params![
                        account.server().as_bytes(),
                        account.user().as_bytes(),
                        channel.as_bytes(),
                        updated_at_us,
                        encode(&body)?,
                        next_revision,
                        encode(&references)?
                    ],
                )?;
                crate::expressions::owned::retain_owner(
                    tx,
                    account,
                    "draft",
                    channel,
                    &body.message.attachments,
                )?;
                u64::try_from(next_revision).map_err(|_| OutgoingError::InvalidData)
            })
            .await
    }
}

fn current_revision(
    tx: &Transaction<'_>,
    account: AccountId,
    channel: Uuid,
) -> Result<i64, OutgoingError> {
    let revision = tx
        .query_row(
            DRAFT_REVISION_SQL,
            params![
                account.server().as_bytes(),
                account.user().as_bytes(),
                channel.as_bytes()
            ],
            |row| row.get(0),
        )
        .optional()?;
    Ok(revision.unwrap_or(0))
}

pub(super) fn clear_captured(
    tx: &Transaction<'_>,
    account: AccountId,
    local: Uuid,
) -> Result<(), OutgoingError> {
    // Clear only the captured revision; a newer draft is unrelated device-owned work.
    let changed = tx.execute(
        DRAFT_CLEAR_CAPTURED_SQL,
        params![
            account.server().as_bytes(),
            account.user().as_bytes(),
            local.as_bytes()
        ],
    )?;
    if changed != 0 {
        let channel: Vec<u8> = tx.query_row(
            "SELECT channel_id FROM operations WHERE local_id=?1",
            [local.as_bytes()],
            |row| row.get(0),
        )?;
        let channel = Uuid::from_slice(&channel).map_err(|_| OutgoingError::InvalidData)?;
        crate::expressions::owned::release_owner(tx, account, "draft", channel)?;
    }
    Ok(())
}

fn load_in_tx(
    tx: &Transaction<'_>,
    session: &Session,
    channel: Uuid,
) -> Result<(Option<Draft>, Vec<files::Reference>), OutgoingError> {
    visible(tx, session)?;
    load_row(tx, session.account(), channel)
}

fn load_row(
    tx: &Transaction<'_>,
    account: AccountId,
    channel: Uuid,
) -> Result<(Option<Draft>, Vec<files::Reference>), OutgoingError> {
    type DraftRow = (i64, Option<Vec<u8>>, i64, Option<Vec<u8>>);
    let row: Option<DraftRow> = tx
        .query_row(
            DRAFT_SELECT_SQL,
            params![
                account.server().as_bytes(),
                account.user().as_bytes(),
                channel.as_bytes()
            ],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((revision, body, updated_at_us, references)) = row else {
        return Ok((None, Vec::new()));
    };
    let mut body: DraftBody =
        body.map_or_else(|| Ok(DraftBody::default()), |bytes| decode(&bytes))?;
    let references: Vec<files::Reference> =
        references.map_or_else(|| Ok(Vec::new()), |bytes| decode(&bytes))?;
    files::attach_references(account, &mut body.message.attachments, &references)?;
    Ok((
        Some(Draft {
            revision: u64::try_from(revision).map_err(|_| OutgoingError::InvalidData)?,
            body,
            updated_at_us,
        }),
        references,
    ))
}

/// The durable relationship between the new operation and the editor that produced it.
#[derive(Clone, Copy)]
pub(super) enum Capture {
    Independent,
    UntilSent(u64),
    Transfer(u64),
}

impl Capture {
    pub(super) const fn revision(self) -> Option<u64> {
        match self {
            Self::Independent => None,
            Self::UntilSent(revision) | Self::Transfer(revision) => Some(revision),
        }
    }

    pub(super) fn db_revision(self) -> Result<Option<i64>, OutgoingError> {
        self.revision()
            .map(i64::try_from)
            .transpose()
            .map_err(|_| OutgoingError::StaleDraft)
    }

    /// Runs in the inserting transaction. A rejection rolls the operation back with the draft.
    pub(super) fn admit(
        self,
        tx: &Transaction<'_>,
        account: AccountId,
        channel: Uuid,
        local: Uuid,
    ) -> Result<(), OutgoingError> {
        if let Some(revision) = self.revision() {
            let current = current_revision(tx, account, channel)?;
            if u64::try_from(current).ok() != Some(revision) {
                return Err(OutgoingError::StaleDraft);
            }
            if current == i64::MAX {
                return Err(OutgoingError::InvalidData);
            }
        }
        if matches!(self, Self::Transfer(_)) {
            clear_captured(tx, account, local)?;
        }
        Ok(())
    }
}
