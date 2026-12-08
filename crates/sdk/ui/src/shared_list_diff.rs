//! Edits between consecutive publications of one projection, which share their unchanged rows'
//! `Arc`s; anything the pointer walk cannot place goes to the identity-indexed algorithm.

use std::sync::Arc;

use eyeball_im::VectorDiff;
use imbl::Vector;

use crate::list_diff::between_by;

/// How far [`between_shared`] looks ahead for a displaced row before handing the rest over.
const LOOKAHEAD: usize = 8;

/// Edits between two listings that share their unchanged rows' `Arc`s, as consecutive
/// publications of one projection do. Walks both in order comparing pointers, so a sparse
/// change costs a pointer comparison per row and no index; an unchanged listing costs nothing.
/// A row that cannot be placed within [`LOOKAHEAD`] rows hands the rest of both listings to
/// [`between_by`], so any input still yields a script that rebuilds `next`. Apply a script
/// as one batch: a reordered row can appear twice partway through it (inserted before its old
/// copy is removed); only the end state has unique identities.
pub(crate) fn between_shared<T, K: Ord>(
    previous: &Vector<Arc<T>>,
    next: &Vector<Arc<T>>,
    identity: impl Fn(&Arc<T>) -> K,
) -> Vec<VectorDiff<Arc<T>>> {
    if previous.ptr_eq(next) {
        return Vec::new();
    }
    let (mut before, mut after) = (previous.focus(), next.focus());
    // `index` is the position in the list being rebuilt: `next[..index]`, then `previous[kept..]`.
    let (mut kept, mut index) = (0, 0);
    let mut diffs = Vec::new();
    loop {
        let (old, new) = match (before.get(kept), after.get(index)) {
            (None, None) => return diffs,
            (None, Some(_)) => {
                let tail = next.clone().split_off(index);
                diffs.extend(tail.into_iter().map(|value| VectorDiff::PushBack { value }));
                return diffs;
            }
            (Some(_), None) => {
                let removed = previous.len() - kept;
                diffs.extend((0..removed).map(|_| VectorDiff::Remove { index }));
                return diffs;
            }
            (Some(old), Some(new)) => (Arc::clone(old), Arc::clone(new)),
        };
        if Arc::ptr_eq(&old, &new) {
            kept += 1;
            index += 1;
            continue;
        }
        let (old_key, new_key) = (identity(&old), identity(&new));
        if old_key == new_key {
            diffs.push(VectorDiff::Set { index, value: new });
            kept += 1;
            index += 1;
        } else if (1..=LOOKAHEAD).any(|ahead| {
            after
                .get(index + ahead)
                .is_some_and(|row| identity(row) == old_key)
        }) {
            // `new` arrived before a row both listings keep.
            diffs.push(VectorDiff::Insert { index, value: new });
            index += 1;
        } else if (1..=LOOKAHEAD).any(|ahead| {
            before
                .get(kept + ahead)
                .is_some_and(|row| identity(row) == new_key)
        }) {
            // `old` left from before a row both listings keep.
            diffs.push(VectorDiff::Remove { index });
            kept += 1;
        } else {
            return with_rest(diffs, previous, next, (kept, index), &identity);
        }
    }
}

/// `diffs` so far, then [`between_by`]'s edits from `previous[kept..]` to `next[index..]`,
/// moved to where that rest starts. A Reset of the rest resets the whole listing.
fn with_rest<T, K: Ord>(
    mut diffs: Vec<VectorDiff<Arc<T>>>,
    previous: &Vector<Arc<T>>,
    next: &Vector<Arc<T>>,
    (kept, index): (usize, usize),
    identity: impl Fn(&Arc<T>) -> K,
) -> Vec<VectorDiff<Arc<T>>> {
    let rest = between_by(
        &previous.clone().split_off(kept),
        &next.clone().split_off(index),
        identity,
        Arc::ptr_eq,
    );
    for diff in rest {
        let moved = match diff {
            VectorDiff::Remove { index: at } => VectorDiff::Remove { index: index + at },
            VectorDiff::Set { index: at, value } => VectorDiff::Set {
                index: index + at,
                value,
            },
            VectorDiff::Insert { index: at, value } => VectorDiff::Insert {
                index: index + at,
                value,
            },
            VectorDiff::PushBack { value } => VectorDiff::PushBack { value },
            _ => {
                return vec![VectorDiff::Reset {
                    values: next.clone(),
                }];
            }
        };
        diffs.push(moved);
    }
    diffs
}

#[cfg(test)]
mod tests {
    //! Replays every small transition and bounds the work of a sparse change; no clock.

    use super::*;
    use std::cell::Cell;

    /// Rows of `ids`, reusing `shared`'s `Arc` for each id it holds, as a projection does.
    fn shared_rows(ids: &[u16], shared: &Vector<Arc<u16>>) -> Vector<Arc<u16>> {
        ids.iter()
            .map(|id| {
                shared
                    .iter()
                    .find(|row| ***row == *id)
                    .map_or_else(|| Arc::new(*id), Arc::clone)
            })
            .collect()
    }

    #[test]
    fn shared_rows_rebuild_every_small_transition_with_kept_or_fresh_rows() {
        let lists: Vec<Vec<u16>> = (0..5)
            .flat_map(|a| (0..5).flat_map(move |b| (0..5).map(move |c| vec![a, b, c])))
            .filter(|ids| ids[0] != ids[1] && ids[0] != ids[2] && ids[1] != ids[2])
            .flat_map(|ids| (0..=3).map(move |length| ids[..length].to_vec()))
            .collect();
        for previous in &lists {
            let before = shared_rows(previous, &Vector::new());
            for next in &lists {
                // Kept rows share their Arc; a replaced row (the same id, a new Arc) must Set.
                for fresh in [false, true] {
                    let after = if fresh {
                        shared_rows(next, &Vector::new())
                    } else {
                        shared_rows(next, &before)
                    };
                    let mut applied = before.clone();
                    for diff in between_shared(&before, &after, |row| **row) {
                        diff.apply(&mut applied);
                    }
                    assert_eq!(applied.len(), after.len());
                    assert!(applied.iter().zip(&after).all(|(a, b)| Arc::ptr_eq(a, b)));
                }
            }
        }
    }

    #[test]
    fn a_sparse_change_in_a_large_shared_listing_examines_only_the_changed_rows() {
        let before: Vector<Arc<u32>> = (0..50_000).map(Arc::new).collect();
        let mut moved_out = before.clone();
        moved_out.remove(25_000);
        let mut replaced = before.clone();
        replaced.set(25_000, Arc::new(25_000));
        let mut arrived = before.clone();
        arrived.insert(25_000, Arc::new(50_000));
        for after in [moved_out, replaced, arrived, before.clone()] {
            let calls = Cell::new(0);
            let diffs = between_shared(&before, &after, |row| {
                calls.set(calls.get() + 1);
                **row
            });
            assert!(diffs.len() <= 1, "one edit for one change");
            assert!(
                calls.get() <= 2 * (LOOKAHEAD + 1),
                "{} identity calls",
                calls.get()
            );
            let mut applied = before.clone();
            for diff in diffs {
                diff.apply(&mut applied);
            }
            assert!(applied.iter().zip(&after).all(|(a, b)| Arc::ptr_eq(a, b)));
        }
    }

    #[test]
    fn displaced_rows_beyond_the_lookahead_hand_over_to_the_full_diff() {
        let before: Vector<Arc<u32>> = (0..200).map(Arc::new).collect();
        // Twenty rows leave at once: more than the lookahead can place.
        let after: Vector<Arc<u32>> = before
            .iter()
            .filter(|row| !(50..70).contains(&***row))
            .cloned()
            .collect();
        let mut applied = before.clone();
        for diff in between_shared(&before, &after, |row| **row) {
            diff.apply(&mut applied);
        }
        assert!(applied.iter().zip(&after).all(|(a, b)| Arc::ptr_eq(a, b)));
        assert_eq!(applied.len(), after.len());
    }
}
