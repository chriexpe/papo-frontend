//! Apply a coalesced presence change to the previous alphabetic listing. Each saved row
//! carries its rank in the current roster, so a move searches the two existing groups.
use super::{
    AccountActivity, Grouper, ListedMember, MemberGroups, MemberListing, PresenceMark,
    ResourceSnapshot, same_presence,
};
use imbl::ordmap::DiffItem;
use std::sync::Arc;

impl Grouper {
    pub(super) fn changed_presence(
        &mut self,
        image: &ResourceSnapshot,
        previous: &AccountActivity,
        current: &AccountActivity,
        last: &MemberGroups,
    ) -> Option<MemberGroups> {
        if same_presence(previous, current) {
            return None;
        }
        let MemberListing::Grouped { online, offline } = &last.listing else {
            return self.rebuild(image, current, last);
        };
        if !current.presence_known || current.generation != image.generation {
            return self.rebuild(image, current, last);
        }
        // A coalesced bulk sync gets one full projection. Count only to a bounded cutoff
        // before moving any rows, so the fallback never pays for a partial rebuild as well.
        let changes = || previous.presence.diff(&current.presence);
        let sparse_limit = self.entries.len().div_ceil(32).min(64);
        if changes().nth(sparse_limit).is_some() {
            return self.rebuild(image, current, last);
        }
        let (mut online, mut offline) = (online.clone(), offline.clone());
        let mut moved = false;
        for diff in changes() {
            let id = match diff {
                DiffItem::Add(id, _)
                | DiffItem::Remove(id, _)
                | DiffItem::Update { new: (id, _), .. } => id,
            };
            let Some((rank, old)) = self.listed.get(id) else {
                continue;
            };
            let rank = *rank;
            let row = self.project_row(&self.entries[rank], current, true);
            if Arc::ptr_eq(&row, old) {
                continue;
            }
            let was_offline = old.presence == Some(PresenceMark::Offline);
            let is_offline = row.presence == Some(PresenceMark::Offline);
            let (from, other) = if was_offline {
                (&mut offline, &mut online)
            } else {
                (&mut online, &mut offline)
            };
            let compare = |member: &Arc<ListedMember>| self.listed[&member.member.id].0.cmp(&rank);
            let from_pos = from
                .binary_search_by(compare)
                .expect("existing row in its current group");
            if was_offline == is_offline {
                from.set(from_pos, Arc::clone(&row));
            } else {
                from.remove(from_pos);
                let to_pos = other
                    .binary_search_by(compare)
                    .expect_err("row is changing groups");
                other.insert(to_pos, Arc::clone(&row));
            }
            self.listed.insert(*id, (rank, row));
            moved = true;
        }
        moved.then_some(MemberGroups {
            generation: image.generation,
            listing: MemberListing::Grouped { online, offline },
        })
    }
}
