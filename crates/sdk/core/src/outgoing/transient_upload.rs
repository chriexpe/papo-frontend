//! Attachment preparation for one immediate scoped upload, using the existing staging/edit pipeline.
//! This module creates no durable operation, draft, retry or outgoing progress publication.

use super::{
    OutgoingAttachmentContent, OutgoingError, OutgoingMessage, StagingFailure, files::Reference,
    stream::StagedFileStream,
};
use crate::{ClientError, Session, Uuid};
use papo_api::StreamedMessageAttachment;
use std::{
    io::{self, Cursor, Read},
    sync::Arc,
};
use tokio_util::sync::CancellationToken;

/// Preparation failed before transport admission; neither category is an ambiguous server outcome.
pub(crate) enum TransientUploadError {
    /// A shared validation, staging, transformation or file-opening failure.
    Attachment(OutgoingError),
    /// The caller's asynchronous copy or preparation produced no file.
    Staging(StagingFailure),
}

impl From<OutgoingError> for TransientUploadError {
    fn from(error: OutgoingError) -> Self {
        Self::Attachment(error)
    }
}

/// Fully prepared metadata plus consumed-once file streams. The message retains staging pins.
pub(crate) struct TransientUpload {
    /// Final names, embeds and spoiler positions, after every requested edit.
    pub(crate) message: OutgoingMessage,
    /// Shared hash-checked streams, with no ordinary outgoing operation identity.
    pub(crate) attachments: Vec<StreamedMessageAttachment>,
}

/// Runs on the owning SDK runtime. `stop` fences both preparation and the HTTP body by its
/// original generation and by caller abandonment, without canceling another owner's file copy.
pub(crate) async fn prepare(
    session: &Session,
    mut message: OutgoingMessage,
    stop: &CancellationToken,
) -> Result<TransientUpload, TransientUploadError> {
    message.validate()?;
    let registry = &session.client.inner.registry;
    for attachment in &mut message.attachments {
        if stop.is_cancelled() || session.is_closed() {
            return Err(OutgoingError::Session(ClientError::Closed).into());
        }
        let staged = match attachment.take_content() {
            OutgoingAttachmentContent::Bytes(bytes) => {
                let reader = StoppedReader {
                    inner: Cursor::new(bytes),
                    stop: stop.clone(),
                };
                registry.stage_source(session, reader, Uuid::nil()).await?
            }
            OutgoingAttachmentContent::Staged(staged) => staged,
            OutgoingAttachmentContent::Pending(pending) => tokio::select! {
                biased;
                () = stop.cancelled() => return Err(TransientUploadError::Staging(StagingFailure::Cancelled)),
                () = session.inner.root.cancelled() => return Err(OutgoingError::Session(ClientError::Closed).into()),
                staged = pending.staged() => staged.map_err(TransientUploadError::Staging)?,
            },
            OutgoingAttachmentContent::Released => return Err(OutgoingError::InvalidInput.into()),
        };
        if staged.account() != session.account() {
            return Err(OutgoingError::NotFound.into());
        }
        // A loaded draft's handle may have relied on its durable reference; pin its original
        // explicitly so a concurrent draft replacement cannot collect it during preparation.
        let pin = session.inner.outgoing.pin_staged(staged.digest_hex());
        attachment.set_staged(staged.pinned(pin));
    }
    registry
        .outgoing_apply_edits(session, &mut message, Uuid::nil(), Some(stop))
        .await?;
    message.validate()?;
    let items = message
        .attachments
        .iter()
        .map(|attachment| {
            let staged = attachment.staged().ok_or(OutgoingError::InvalidData)?;
            Ok((
                attachment.filename.clone(),
                Reference {
                    digest: *staged.digest(),
                    size_bytes: staged.size_bytes(),
                },
            ))
        })
        .collect::<Result<Vec<_>, OutgoingError>>()?;
    let opened = registry.open_upload_files(session, items).await?;
    let lease = Arc::clone(&registry.lease);
    let attachments = opened
        .into_iter()
        .map(|item| {
            let size_bytes = item.reference.size_bytes;
            let stream = StagedFileStream::new(
                session,
                item.file,
                item.reference,
                stop.clone(),
                Arc::clone(&lease),
                None,
            );
            StreamedMessageAttachment {
                filename: item.filename,
                size_bytes,
                stream: Box::pin(stream),
            }
        })
        .collect();
    Ok(TransientUpload {
        message,
        attachments,
    })
}

/// The bounded inline compatibility path also stops between its shared staging chunks.
struct StoppedReader<R> {
    inner: R,
    stop: CancellationToken,
}
impl<R: Read> Read for StoppedReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.stop.is_cancelled() {
            return Err(io::Error::other("upload preparation cancelled"));
        }
        self.inner.read(buffer)
    }
}
