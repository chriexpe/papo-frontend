//! A tile's trim or size and its preparation (`docs/design.md` §14.10, "Save prepares, Send
//! never waits"; `Papo-D7d-mock.html`, the tray's tile states): where its recording can be cut,
//! the SDK's preparation of its edit while it matches, how far it has got and what it came to,
//! whether one is needed, and an oversized video waiting for an edit that brings it under the
//! limit.

use papo_sdk::{
    AttachmentEdit, ExportError, ExportFailure, MAX_ATTACHMENT_BYTES, PreparedAttachment,
    PreparedReport, SizeChoice, StagedAttachment, StagingFailure, TrimCut, TrimGrid,
};

use super::{Inspection, Tile};

/// Where a tile's preparation stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Preparation {
    /// Being written; how far, in thousandths.
    Running(u16),
    /// Written: the file that goes.
    Ready(StagedAttachment),
    /// It could not be written; the SDK refuses the edit at Send too.
    Failed(StagingFailure),
}

impl Tile {
    /// Where its recording can be cut, once inspected and when it can.
    pub(crate) fn trimming(&self) -> Option<TrimGrid> {
        match self.inspection {
            Inspection::CleanableMedia { trimming } => trimming,
            _ => None,
        }
    }

    /// Its preparation, while it matches the file and the edit: a stale
    /// one is never shown or sent.
    pub(crate) fn preparation(&self) -> Option<Preparation> {
        let prepared = self.current_preparation()?;
        Some(match prepared.outcome() {
            None => Preparation::Running(prepared.progress_permille()),
            Some(Ok(staged)) => Preparation::Ready(staged),
            Some(Err(failure)) => Preparation::Failed(failure),
        })
    }

    /// What its preparation came to, once ready.
    pub(crate) fn report(&self) -> Option<PreparedReport> {
        match self.preparation()? {
            Preparation::Ready(_) => self.current_preparation()?.report(),
            _ => None,
        }
    }

    pub(super) fn current_preparation(&self) -> Option<&PreparedAttachment> {
        let staged = self.staged()?;
        self.prepared
            .as_ref()
            .filter(|prepared| prepared.is_for(staged, &self.edit))
    }

    /// Whether it needs a preparation started: staged, trimmed or sized, and none for its edit
    /// yet, or one that failed for a reason other than the file and the edit (storage, the
    /// account, a stop): that one is tried again.
    pub(crate) fn needs_preparation(&self) -> bool {
        let settled = match self.preparation() {
            None => false,
            Some(Preparation::Failed(failure)) => is_final(failure),
            Some(Preparation::Running(_) | Preparation::Ready(_)) => true,
        };
        self.edit.exports() && self.staged().is_some() && !settled
    }

    /// Whether its ring shows: its copy runs, or its edit is being written.
    pub(crate) fn busy(&self) -> bool {
        self.preparing() || matches!(self.preparation(), Some(Preparation::Running(_)))
    }

    /// How far its edit is written, 0 to 1, while it is.
    pub(crate) fn progress(&self) -> Option<f32> {
        match self.preparation()? {
            Preparation::Running(permille) => Some(f32::from(permille) / 1000.0),
            _ => None,
        }
    }

    /// Whether it is a video over the attachment limit, sent only once trimmed or fitted.
    pub(crate) fn oversized(&self) -> bool {
        self.size_bytes
            .is_some_and(|size| size > MAX_ATTACHMENT_BYTES)
    }

    /// What the tile counts toward its message's limit, in bytes: once prepared, the prepared
    /// file; before, the original's size, or an oversized video's ceiling (it can only go
    /// trimmed or fitted, and is measured then). `None` when not known yet.
    pub(crate) fn counted_bytes(&self) -> Option<u64> {
        match self.preparation() {
            Some(Preparation::Ready(staged)) => Some(staged.size_bytes()),
            // Until measured, an oversized video holds its ceiling: what it may come to.
            _ if self.oversized() => self.ceiling(),
            _ => self.size_bytes,
        }
    }

    /// The most its size choice lets it come to, in bytes, when it has one.
    fn ceiling(&self) -> Option<u64> {
        match self.edit.size {
            SizeChoice::FitTo { max_bytes }
            | SizeChoice::Automatic { max_bytes, .. }
            | SizeChoice::Smaller { max_bytes } => Some(max_bytes),
            _ => None,
        }
    }

    /// Whether Send must wait for an edit: an oversized video with none that trims or fits it.
    pub(crate) fn awaits_edit(&self) -> bool {
        self.oversized() && !self.edit.exports()
    }

    /// Whether it is made smaller: fitted to a size, or compacted automatically once that
    /// was kept (an automatic size that kept the original is not marked, nor one still
    /// running: it may not be).
    pub(crate) fn resized(&self) -> bool {
        match self.edit.size {
            SizeChoice::Original => false,
            SizeChoice::Automatic { .. } | SizeChoice::Smaller { .. } => {
                self.report().is_some_and(|report| report.compacted)
            }
            _ => true,
        }
    }

    /// Why an automatic size went without compacting, when it did.
    pub(crate) fn not_compacted(&self) -> Option<papo_sdk::video_plan::NotCompacted> {
        if !matches!(
            self.edit.size,
            SizeChoice::Automatic { .. } | SizeChoice::Smaller { .. }
        ) {
            return None;
        }
        let report = self.report().filter(|report| !report.compacted)?;
        Some(
            report
                .not_compacted
                .unwrap_or(papo_sdk::video_plan::NotCompacted::TooLittleSaved),
        )
    }

    /// Whether "Use original" applies: a failed trim or size of a file that can go as it is.
    pub(crate) fn can_use_original(&self) -> bool {
        !self.oversized() && matches!(self.preparation(), Some(Preparation::Failed(_)))
    }

    /// Its edit without the trim and size, keeping the name and Anonymize: the file goes as it
    /// is.
    pub(crate) fn original_edit(&self) -> AttachmentEdit {
        AttachmentEdit {
            trim: None,
            size: SizeChoice::Original,
            cut: TrimCut::Lossless,
            allow_height: None,
            ..self.edit
        }
    }

    /// Lets a failed preparation be tried again.
    pub(crate) fn retry_preparation(&mut self) {
        if matches!(self.preparation(), Some(Preparation::Failed(_))) {
            self.prepared = None;
        }
    }

    /// Why its preparation failed with a measured size over the limit: the ceiling it passed.
    pub(crate) fn over_limit(&self) -> Option<u64> {
        match self.preparation()? {
            Preparation::Failed(StagingFailure::Export(ExportError::Failed(
                ExportFailure::OverLimit,
            ))) => Some(match self.edit.size {
                SizeChoice::FitTo { max_bytes } => max_bytes.min(MAX_ATTACHMENT_BYTES),
                _ => MAX_ATTACHMENT_BYTES,
            }),
            _ => None,
        }
    }
}

/// Whether a failure says something about the file or the edit (it would fail again): not
/// tried again on its own.
fn is_final(failure: StagingFailure) -> bool {
    !matches!(
        failure,
        StagingFailure::Export(ExportError::Failed(
            ExportFailure::Stopped | ExportFailure::Io(_) | ExportFailure::TimedOut,
        )) | StagingFailure::Cancelled
            | StagingFailure::Budget
            | StagingFailure::Storage
            | StagingFailure::Unreadable(_)
    )
}
