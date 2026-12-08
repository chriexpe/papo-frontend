//! Incremental member-pane delivery for consumers that cannot share Rust vector storage.
//!
//! The existing member-group projection owns order, presence and Arc reuse. This adapter only
//! translates consecutive observed listings through the shared identity-aware diff algorithm,
//! walking the rows both listings share by pointer so a sparse presence change stays sparse work.

use crate::{ListedMember, MemberGroups, MemberGroupsSubscription, MemberListing};
use eyeball_im::VectorDiff;
use futures_util::{Stream, StreamExt};
use imbl::Vector;
use papo_sdk::Generation;
use std::{pin::Pin, sync::Arc};

/// Which presentation the roster currently supports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberGroupKind {
    /// Reconciled roster has not arrived.
    Loading,
    /// Complete roster, but no current presence evidence.
    Unsorted,
    /// Complete roster split into online and offline groups.
    Grouped,
}

/// Atomic group baseline. Only vectors admitted by `kind` contain rows.
#[derive(Clone, Debug)]
pub struct MemberGroupSnapshot {
    /// Monotonic sequence for this observer.
    pub version: u64,
    /// Account resource generation.
    pub generation: Generation,
    /// Current grouping mode.
    pub kind: MemberGroupKind,
    /// Ungrouped members when presence is unknown.
    pub unsorted: Vector<Arc<ListedMember>>,
    /// Available, Away and Busy members.
    pub online: Vector<Arc<ListedMember>>,
    /// Offline members.
    pub offline: Vector<Arc<ListedMember>>,
}

/// Apply the complete batch atomically, including its mode and generation.
#[derive(Clone, Debug)]
pub struct MemberGroupUpdate {
    /// Sequence after applying this batch.
    pub version: u64,
    /// Account resource generation.
    pub generation: Generation,
    /// Current grouping mode.
    pub kind: MemberGroupKind,
    /// Changes to the ungrouped roster.
    pub unsorted: Vec<VectorDiff<Arc<ListedMember>>>,
    /// Changes to online rows.
    pub online: Vec<VectorDiff<Arc<ListedMember>>>,
    /// Changes to offline rows.
    pub offline: Vec<VectorDiff<Arc<ListedMember>>>,
}

/// Pull-driven incremental group observation; slow consumers retain bounded source state.
pub struct MemberGroupChanges {
    /// Initial lists captured together with the original source stream.
    pub snapshot: MemberGroupSnapshot,
    /// Subsequent sequential batches; no foreign-side reconciler is required.
    pub stream: Pin<Box<dyn Stream<Item = MemberGroupUpdate> + Send>>,
}

impl MemberGroupsSubscription {
    /// Adapts the existing shared groups for boundaries that cannot retain persistent vectors.
    #[must_use]
    pub fn changes(self) -> MemberGroupChanges {
        let snapshot = project(&self.snapshot, 0);
        let initial = snapshot.clone();
        let stream = self.stream.scan(initial, |last, next| {
            let Some(version) = last.version.checked_add(1) else {
                return std::future::ready(None);
            };
            let next = project(&next, version);
            let reset = last.generation != next.generation || last.kind != next.kind;
            let diffs = |before: &Vector<Arc<ListedMember>>, after: &Vector<Arc<ListedMember>>| {
                if reset {
                    vec![VectorDiff::Reset {
                        values: after.clone(),
                    }]
                } else {
                    crate::shared_list_diff::between_shared(before, after, |row| row.member.id)
                }
            };
            let update = MemberGroupUpdate {
                version,
                generation: next.generation,
                kind: next.kind,
                unsorted: diffs(&last.unsorted, &next.unsorted),
                online: diffs(&last.online, &next.online),
                offline: diffs(&last.offline, &next.offline),
            };
            *last = next;
            std::future::ready(Some(update))
        });
        MemberGroupChanges {
            snapshot,
            stream: Box::pin(stream),
        }
    }
}

fn project(value: &MemberGroups, version: u64) -> MemberGroupSnapshot {
    let mut snapshot = MemberGroupSnapshot {
        version,
        generation: value.generation,
        kind: MemberGroupKind::Loading,
        unsorted: Vector::new(),
        online: Vector::new(),
        offline: Vector::new(),
    };
    match &value.listing {
        MemberListing::Loading => {}
        MemberListing::Unsorted(rows) => {
            snapshot.kind = MemberGroupKind::Unsorted;
            snapshot.unsorted = rows.clone();
        }
        MemberListing::Grouped { online, offline } => {
            snapshot.kind = MemberGroupKind::Grouped;
            snapshot.online = online.clone();
            snapshot.offline = offline.clone();
        }
    }
    snapshot
}
