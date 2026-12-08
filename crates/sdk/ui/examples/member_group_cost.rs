//! Synthetic member-pane work report: what one roster or presence change costs the shared
//! grouped projection's own edit, and what `MemberGroupsSubscription::changes` then adds to turn
//! it into incremental rows for a foreign consumer. Excludes sessions, SQLite and rendering.
//! Run with `cargo run --locked --release -p papo-sdk-ui --example member_group_cost`.
//! Durations are advisory and comparable only with identical toolchain/profile/hardware.

use futures_util::{FutureExt, StreamExt, stream};
use imbl::Vector;
use papo_sdk::{Generation, Uuid};
use papo_sdk_ui::{
    ListedMember, MemberGroups, MemberGroupsSubscription, MemberItem, MemberListing, PresenceMark,
};
use std::{sync::Arc, time::Instant};

const REPEATS: usize = 15;

type Rows = Vector<Arc<ListedMember>>;

fn row(rank: usize, presence: PresenceMark, name: &str) -> Arc<ListedMember> {
    let id = Uuid::from_u128(rank as u128 + 1);
    Arc::new(ListedMember {
        member: Arc::new(MemberItem {
            id,
            username: Some(name.to_owned()),
            nickname: None,
            roles: Vec::new(),
            banned: None,
        }),
        presence: Some(presence),
        status_message: None,
    })
}

fn rank(row: &ListedMember) -> u128 {
    row.member.id.as_u128()
}

fn grouped(generation: u64, online: Rows, offline: Rows) -> Arc<MemberGroups> {
    Arc::new(MemberGroups {
        generation: Generation::for_test(generation),
        listing: MemberListing::Grouped { online, offline },
    })
}

/// Half online (even ranks), half offline, each in roster order.
fn baseline(members: usize) -> (Rows, Rows) {
    let mut online = Vector::new();
    let mut offline = Vector::new();
    for rank in 0..members {
        let name = format!("user{rank:06}");
        if rank % 2 == 0 {
            online.push_back(row(rank, PresenceMark::Available, &name));
        } else {
            offline.push_back(row(rank, PresenceMark::Offline, &name));
        }
    }
    (online, offline)
}

/// What the projection's sparse path does for one presence change: a binary search and an
/// in-place set, or a remove and an insert across groups (`presence_updates.rs`).
fn sparse_move(
    online: &mut Rows,
    offline: &mut Rows,
    target: &Arc<ListedMember>,
    to: PresenceMark,
) {
    let key = rank(target);
    let was_offline = target.presence == Some(PresenceMark::Offline);
    let is_offline = to == PresenceMark::Offline;
    let moved = Arc::new(ListedMember {
        member: Arc::clone(&target.member),
        presence: Some(to),
        status_message: None,
    });
    let (from, other) = if was_offline {
        (offline, online)
    } else {
        (online, offline)
    };
    let position = from
        .binary_search_by(|row| rank(row).cmp(&key))
        .unwrap_or_else(|_| unreachable!("row is listed"));
    if was_offline == is_offline {
        from.set(position, moved);
    } else {
        from.remove(position);
        let to = other
            .binary_search_by(|row| rank(row).cmp(&key))
            .unwrap_err();
        other.insert(to, moved);
    }
}

/// What the projection's rebuild path does after a roster change: new vectors of reused rows.
fn rebuilt(rows: impl Iterator<Item = Arc<ListedMember>>) -> (Rows, Rows) {
    let mut online = Vector::new();
    let mut offline = Vector::new();
    for row in rows {
        if row.presence == Some(PresenceMark::Offline) {
            offline.push_back(row);
        } else {
            online.push_back(row);
        }
    }
    (online, offline)
}

struct Measure {
    elapsed_us: Vec<u128>,
    diffs: usize,
    rows_carried: usize,
}

/// One `changes()` step from `before` to `after`, as the foreign boundary pulls it.
fn adapter_step(before: &Arc<MemberGroups>, after: &Arc<MemberGroups>) -> Measure {
    let mut measure = Measure {
        elapsed_us: Vec::new(),
        diffs: 0,
        rows_carried: 0,
    };
    for _ in 0..REPEATS {
        let subscription = MemberGroupsSubscription {
            snapshot: Arc::clone(before),
            stream: Box::pin(stream::iter([Arc::clone(after)])),
        };
        let mut changes = subscription.changes();
        let started = Instant::now();
        let update = changes
            .stream
            .next()
            .now_or_never()
            .flatten()
            .unwrap_or_else(|| unreachable!("one ready update"));
        measure.elapsed_us.push(started.elapsed().as_micros());
        let all = [&update.unsorted, &update.online, &update.offline];
        measure.diffs = all.iter().map(|diffs| diffs.len()).sum();
        measure.rows_carried = all
            .iter()
            .flat_map(|diffs| diffs.iter())
            .map(|diff| match diff {
                eyeball_im::VectorDiff::Reset { values }
                | eyeball_im::VectorDiff::Append { values } => values.len(),
                eyeball_im::VectorDiff::Clear
                | eyeball_im::VectorDiff::PopBack
                | eyeball_im::VectorDiff::PopFront
                | eyeball_im::VectorDiff::Remove { .. }
                | eyeball_im::VectorDiff::Truncate { .. } => 0,
                _ => 1,
            })
            .sum();
        drop(update);
    }
    measure
}

fn median(mut values: Vec<u128>) -> u128 {
    values.sort_unstable();
    values[values.len() / 2]
}

fn report(scenario: &str, members: usize, projection_us: Option<u128>, step: &Measure) {
    let projection = projection_us.map_or_else(|| "null".to_owned(), |us| us.to_string());
    println!(
        "{{\"schema_version\":1,\"scenario\":\"{scenario}\",\"members\":{members},\
         \"projection_edit_us\":{projection},\"adapter_us\":{},\"diffs\":{},\"rows_carried\":{}}}",
        median(step.elapsed_us.clone()),
        step.diffs,
        step.rows_carried
    );
}

/// Times the projection-side edit `edit` on clones of `before`'s groups.
fn projection_edit(
    online: &Rows,
    offline: &Rows,
    edit: impl Fn(&mut Rows, &mut Rows),
) -> (u128, Rows, Rows) {
    let mut times = Vec::new();
    let mut result = (online.clone(), offline.clone());
    for _ in 0..REPEATS {
        let (mut on, mut off) = (online.clone(), offline.clone());
        let started = Instant::now();
        edit(&mut on, &mut off);
        times.push(started.elapsed().as_micros());
        result = (on, off);
    }
    (median(times), result.0, result.1)
}

fn main() {
    for members in [10_000, 50_000] {
        let (online, offline) = baseline(members);
        let before = grouped(1, online.clone(), offline.clone());
        let middle_online = online[online.len() / 2].clone();
        let middle_offline = offline[offline.len() / 2].clone();

        // One member's presence changes within Online (Available → Away).
        let (us, on, off) = projection_edit(&online, &offline, |on, off| {
            sparse_move(on, off, &middle_online, PresenceMark::Away);
        });
        report(
            "presence_same_group",
            members,
            Some(us),
            &adapter_step(&before, &grouped(1, on, off)),
        );

        // One member goes offline.
        let (us, on, off) = projection_edit(&online, &offline, |on, off| {
            sparse_move(on, off, &middle_online, PresenceMark::Offline);
        });
        report(
            "online_to_offline",
            members,
            Some(us),
            &adapter_step(&before, &grouped(1, on, off)),
        );

        // One member comes online.
        let (us, on, off) = projection_edit(&online, &offline, |on, off| {
            sparse_move(on, off, &middle_offline, PresenceMark::Available);
        });
        report(
            "offline_to_online",
            members,
            Some(us),
            &adapter_step(&before, &grouped(1, on, off)),
        );

        // A coalesced burst at the projection's sparse limit (64 changes).
        let burst: Vec<_> = (0..64)
            .map(|n| offline[n * (offline.len() / 64)].clone())
            .collect();
        let (us, on, off) = projection_edit(&online, &offline, |on, off| {
            for target in &burst {
                sparse_move(on, off, target, PresenceMark::Available);
            }
        });
        report(
            "burst_64_online",
            members,
            Some(us),
            &adapter_step(&before, &grouped(1, on, off)),
        );

        // A roster change: one member's metadata changes. The projection rebuilds its vectors.
        let renamed = Arc::new(ListedMember {
            member: Arc::new(MemberItem {
                nickname: Some("renamed".to_owned()),
                ..(*middle_offline.member).clone()
            }),
            ..(*middle_offline).clone()
        });
        let started = Instant::now();
        let (on, off) = rebuilt(online.iter().chain(offline.iter()).map(|row| {
            if Arc::ptr_eq(row, &middle_offline) {
                Arc::clone(&renamed)
            } else {
                Arc::clone(row)
            }
        }));
        let us = started.elapsed().as_micros();
        report(
            "metadata_rebuild",
            members,
            Some(us),
            &adapter_step(&before, &grouped(1, on, off)),
        );

        // A member joins, and one leaves.
        let joined = row(members, PresenceMark::Offline, "joined");
        let (on, off) = rebuilt(online.iter().chain(offline.iter()).cloned().chain([joined]));
        report(
            "member_inserted",
            members,
            None,
            &adapter_step(&before, &grouped(1, on, off)),
        );
        let (on, off) = rebuilt(
            online
                .iter()
                .chain(offline.iter())
                .filter(|row| !Arc::ptr_eq(row, &middle_offline))
                .cloned(),
        );
        report(
            "member_removed",
            members,
            None,
            &adapter_step(&before, &grouped(1, on, off)),
        );

        // A new connection: generation changes, so the step is a Reset.
        report(
            "generation_reset",
            members,
            None,
            &adapter_step(&before, &grouped(2, online.clone(), offline.clone())),
        );
    }
}
