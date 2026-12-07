//! Running an export edit (a video's trim or size, an M4A's trim) through the platform's
//! exporter: one job at a time per client, off the queue's serial lock and the SQLite writer, in
//! private scratch space, its output then staged like any edit's result, cleaned when
//! anonymizing and verified, and admitted only when its measured size fits.
//!
//! Owns the export slot, the scratch directory (`scratch`), the jobs' order and their single
//! correction (`run`), and the report a client shows. Leaves the plan to `video_plan`, the tools
//! to the injected [`crate::MediaExporter`], and the preparation handle to `prepared`.

mod run;
mod scratch;

use super::{
    ClientError, OutgoingError, StagedAttachment, files::Reference, persistence::data_root,
};
use crate::{
    AttachmentEdit, ExportFailure, ExportProgress, ExportStop, MediaContainer, Registry, Session,
    TrimGrid, TrimRange, av_containers, video_plan::ExportRefusal,
};
use std::sync::Arc;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// Why an export edit produced no file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ExportError {
    /// No exporter on this platform.
    #[error("no media exporter")]
    Unavailable,
    /// The plan refused the edit for this file.
    #[error("export refused: {0}")]
    Refused(ExportRefusal),
    /// The exporter, or its result, failed.
    #[error("export failed: {0}")]
    Failed(ExportFailure),
}

/// What an edit's preparation came to, for the client to show beside the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PreparedReport {
    /// The part sent, on the source's timeline, as measured from the result: a lossless cut's
    /// start at its keyframe (its audio from the keyframe's decode time, a few hundredths of a
    /// second earlier) or codec frame, and its end at the last frame kept; an exact cut's range
    /// as asked. `None` for all of it.
    pub range: Option<TrimRange>,
    /// The result's length, as read back from it.
    pub duration_us: Option<u64>,
    /// The video was re-encoded.
    pub reencoded: bool,
    /// The shorter side it was sent at, when lowered.
    pub short_side: Option<u32>,
    /// The original's size, in bytes.
    pub source_bytes: u64,
    /// The result is an automatic size's compaction. With an automatic size and `false`, the
    /// part went as it would without one (the original's own bytes, or its cut): compacting
    /// saved too little, or wasn't tried.
    pub compacted: bool,
    /// Why an automatic size went without compacting, when it did.
    pub not_compacted: Option<crate::video_plan::NotCompacted>,
    /// The frame rate a re-encode was held to, when lowered.
    pub frame_rate: Option<crate::FrameRate>,
}

/// An export's result: staged, cleaned when asked, verified.
pub(super) struct Exported {
    /// `None` when the original goes as it is (an automatic size that kept it).
    pub(super) staged: Option<StagedAttachment>,
    pub(super) report: PreparedReport,
}

impl Registry {
    /// Exports `edit` from `original`, then stages, cleans (when anonymizing) and verifies the
    /// result. `grid` is an audio file's own trim grid (M4A), `None` for video. Stops when
    /// `stop` is cancelled or the account closes.
    pub(super) async fn export_staged(
        &self,
        session: &Session,
        original: &StagedAttachment,
        edit: AttachmentEdit,
        grid: Option<TrimGrid>,
        stop: CancellationToken,
        progress: Arc<watch::Sender<u16>>,
    ) -> Result<Exported, OutgoingError> {
        let exporter = session
            .client
            .inner
            .config
            .media_exporter
            .clone()
            .ok_or(ExportError::Unavailable)?;
        let guard = self
            .copy_guard(session, Some(session.client.inner.outgoing_export.clone()))
            .await?;
        let token = session.inner.tasks.token();
        if session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        let inputs = run::Inputs {
            exporter,
            root: data_root(self)?,
            account: session.account(),
            source: Reference {
                digest: *original.digest(),
                size_bytes: original.size_bytes(),
            },
            edit,
            grid,
            stop: ExportStop::new(stop, session.inner.root.clone()),
            progress: ExportProgress::new(progress, 0, 1000),
            reserved: session.client.inner.outgoing_source_reserved.clone(),
            staging_budget: session.client.inner.config.disk.staging_bytes,
        };
        let lease = self.lease.clone();
        // The slot's permit stays until the output is staged; the hold on the account's files
        // goes with the job, since staging takes its own (a second read hold could wait behind
        // a shutdown waiting for this one).
        let (permit, active) = guard;
        let (produced, output) = tokio::task::spawn_blocking(move || {
            let (_lease, _active) = (lease, active);
            let produced = inputs.produce()?;
            let output = match &produced.output {
                Some(path) => Some(
                    std::fs::File::open(path)
                        .map_err(|error| ExportError::Failed(ExportFailure::Io(error.kind())))?,
                ),
                None => None,
            };
            Ok::<_, ExportError>((produced, output))
        })
        .await
        .map_err(|_| OutgoingError::InvalidData)??;
        let mut report = produced.report;
        report.source_bytes = original.size_bytes();
        let Some(output) = output else {
            drop((permit, token, produced));
            return Ok(Exported {
                staged: None,
                report,
            });
        };
        // The slot stays held until the output is staged: the next export waits for it.
        let staged = self.adopt(session, produced, output, edit).await;
        drop((permit, token));
        Ok(Exported {
            staged: Some(staged?),
            report,
        })
    }

    /// Stages an export's output through the 100 MiB sink, then cleans it when anonymizing and
    /// verifies it: structure always, the keep-list when anonymized.
    async fn adopt(
        &self,
        session: &Session,
        produced: run::Produced,
        output: std::fs::File,
        edit: AttachmentEdit,
    ) -> Result<StagedAttachment, OutgoingError> {
        let exported = self
            .stage_reader(session, output, uuid::Uuid::nil())
            .await
            .map_err(|error| match error {
                // Past the sink's ceiling: the measured file never fits.
                OutgoingError::InvalidInput => ExportError::Failed(ExportFailure::OverLimit).into(),
                other => other,
            })?;
        // The scratch copy goes once its bytes are staged, off the async workers.
        let _ = tokio::task::spawn_blocking(move || drop(produced)).await;
        let container = self
            .read_staged(
                session,
                Reference {
                    digest: *exported.digest(),
                    size_bytes: exported.size_bytes(),
                },
                |reader| {
                    av_containers::recognise(reader)?
                        .ok_or(ExportError::Failed(ExportFailure::BadOutput).into())
                },
            )
            .await?;
        self.finish_export(session, &exported, container, edit)
            .await
    }

    /// Cleans `exported` when anonymizing, and verifies what is sent.
    async fn finish_export(
        &self,
        session: &Session,
        exported: &StagedAttachment,
        container: MediaContainer,
        edit: AttachmentEdit,
    ) -> Result<StagedAttachment, OutgoingError> {
        if !matches!(container, MediaContainer::Mp4 | MediaContainer::Matroska) {
            return Err(ExportError::Failed(ExportFailure::BadOutput).into());
        }
        let clean = AttachmentEdit {
            anonymize: edit.anonymize,
            ..AttachmentEdit::default()
        };
        self.verify_or_clean(session, exported, container, clean)
            .await
    }
}

impl Registry {
    pub(super) async fn outgoing_inspect_export(
        &self,
        session: &Session,
        staged: &StagedAttachment,
    ) -> Result<super::attachment_service::ExportInspection, OutgoingError> {
        if staged.account() != session.account() {
            return Err(OutgoingError::NotFound);
        }
        let exporter = session
            .client
            .inner
            .config
            .media_exporter
            .clone()
            .ok_or(ExportError::Unavailable)?;
        let guard = self.copy_guard(session, None).await?;
        let token = session.inner.tasks.token();
        if session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        let root = data_root(self)?;
        let account = session.account();
        let source = Reference {
            digest: *staged.digest(),
            size_bytes: staged.size_bytes(),
        };
        let stop = ExportStop::new(CancellationToken::new(), session.inner.root.clone());
        let lease = self.lease.clone();
        tokio::task::spawn_blocking(move || {
            let (_guard, _token, _lease) = (guard, token, lease);
            super::files::verify_staged_metadata(&root, account, source)?;
            let staging = crate::DataRoot::new(&root).outgoing_files(account);
            let path = super::files::blob_path(&staging, &source.digest);
            let facts = exporter.probe(&path, &stop).map_err(ExportError::Failed)?;
            Ok(super::attachment_service::ExportInspection {
                facts,
                capabilities: exporter.capabilities(),
            })
        })
        .await
        .map_err(|_| OutgoingError::InvalidData)?
    }
}

/// Removes what exports of `account` left after a crash in an earlier run, at collection.
pub(super) fn sweep_scratch(
    root: &std::path::Path,
    account: crate::AccountId,
) -> Result<(), crate::StorageError> {
    scratch::sweep(&crate::DataRoot::new(root).outgoing_scratch(account))
}
