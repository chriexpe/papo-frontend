//! A tile's trim and its preparation (`docs/design.md` §14.10, "Save
//! prepares, Send never waits"): where its recording can be cut, the SDK's
//! preparation of its edit while it matches, and whether one is needed.

use papo_sdk::{PreparedAttachment, StagedAttachment, StagingFailure, TrimGrid};

use super::{Inspection, Tile};

/// Where a tile's preparation stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Preparation {
    /// The trim is being written.
    Running,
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
            None => Preparation::Running,
            Some(Ok(staged)) => Preparation::Ready(staged),
            Some(Err(failure)) => Preparation::Failed(failure),
        })
    }

    pub(super) fn current_preparation(&self) -> Option<&PreparedAttachment> {
        let staged = self.staged()?;
        self.prepared
            .as_ref()
            .filter(|prepared| prepared.is_for(staged, &self.edit))
    }

    /// Whether it needs a preparation started: staged, trimmed, and none
    /// for its edit yet, or one that failed for a reason other than the
    /// file (storage, the account): that one is tried again.
    pub(crate) fn needs_preparation(&self) -> bool {
        let settled = match self.preparation() {
            None => false,
            Some(Preparation::Failed(failure)) => failure == StagingFailure::Refused,
            Some(Preparation::Running | Preparation::Ready(_)) => true,
        };
        self.edit.trim.is_some() && self.staged().is_some() && !settled
    }

    /// Whether its ring shows: its copy runs, or its trim is being written.
    pub(crate) fn busy(&self) -> bool {
        self.preparing() || self.preparation() == Some(Preparation::Running)
    }
}
