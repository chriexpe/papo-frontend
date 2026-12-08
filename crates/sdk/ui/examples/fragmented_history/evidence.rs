//! Observe the admitted channel's physical SQLite rows without leaving a reader across maintenance.

use crate::fixture::Result;
use papo_sdk::{HistorySnapshot, MessageKey};
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

pub fn state(cache: &Path, snapshot: &HistorySnapshot, stage: &str) -> Result {
    let db = Connection::open_with_flags(cache, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let (messages, chunks, items): (i64, i64, i64) = db.query_row(
        "SELECT (SELECT count(*) FROM messages WHERE set_id=h.current_set),
                (SELECT count(*) FROM chunks WHERE set_id=h.current_set),
                (SELECT count(*) FROM chunk_items WHERE set_id=h.current_set) FROM history_channels h",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(usize::try_from(chunks)?, snapshot.chunks.len());
    // No detached pins in this recipe. The physical message table must contain
    // exactly the held rows and durable tombstones, including after reclamation.
    let mut physical = std::collections::BTreeSet::new();
    let mut query = db.prepare(
        "SELECT id FROM messages WHERE set_id IN (SELECT current_set FROM history_channels)",
    )?;
    for id in query.query_map([], |row| row.get::<_, Vec<u8>>(0))? {
        physical.insert(papo_sdk::Uuid::from_slice(&id?)?);
    }
    let mut expected: std::collections::BTreeSet<_> = snapshot.tombstones.iter().copied().collect();
    for message in &snapshot.messages {
        expected.insert(MessageKey::from_message(message)?.message_id);
    }
    assert!(
        physical == expected,
        "SQLite and the published history disagree on held or deleted rows"
    );
    let coverage = snapshot.coverage()?;
    let mut missing_ranges = 0;
    let mut proven = 0;
    let mut previous: Option<MessageKey> = None;
    for message in &snapshot.messages {
        let next = MessageKey::from_message(message)?;
        if let Some(last) = previous {
            assert!(next > last);
            let complete = coverage.range(Some(last), Some(next))?.complete;
            proven += usize::from(complete);
            // Seed IDs increase with chronology. Deletions are isolated, hence a jump over
            // two or more IDs always contains a server message which was never held or evicted.
            if next.message_id.as_u128() > last.message_id.as_u128() + 2 {
                missing_ranges += 1;
                assert!(!complete, "an unknown interval was marked complete");
            }
        }
        previous = Some(next);
    }
    let first = snapshot.messages.front().ok_or("empty measurement")?;
    assert!(
        !coverage
            .range(None, Some(MessageKey::from_message(first)?))?
            .complete
    );
    assert_eq!(
        coverage.range(previous, None)?.complete,
        snapshot.server_live_complete
    );
    assert!(!coverage.range(None, None)?.complete);
    println!(
        "{}",
        serde_json::json!({"stage":stage,"held":snapshot.messages.len(),"chunks":chunks,"gaps":snapshot.gaps.len(),
        "unknown_internal_ranges":missing_ranges,"proven_neighbor_ranges":proven,"tombstones":snapshot.tombstones.len(),
        "sqlite_message_rows":messages,"sqlite_item_rows":items})
    );
    Ok(())
}
