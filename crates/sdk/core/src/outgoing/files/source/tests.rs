//! Verifies source classification, physical sealing and shared claims without running an export.

use super::*;
use std::fs;
const BUDGET: u64 = 2 * 1024 * 1024 * 1024;

#[test]
fn video_heads_are_recognised_and_audio_or_pictures_are_not() {
    let mp4 = b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00isomiso2";
    let mov = b"\x00\x00\x00\x14ftypqt  \x00\x00\x00\x00qt  ";
    let m4a = b"\x00\x00\x00\x20ftypM4A \x00\x00\x00\x00M4A mp42";
    let heic = b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00mif1heic";
    let large = b"\x00\x00\x00\x01ftyp\x00\x00\x00\x00\x00\x00\x00\x20mp42\x00\x00";
    assert!(is_video_head(mp4) && is_video_head(mov) && is_video_head(large));
    assert!(is_video_head(&[0x1A, 0x45, 0xDF, 0xA3, 0x9F]));
    assert!(!is_video_head(m4a) && !is_video_head(heic));
    assert!(!is_video_head(b"OggS\x00") && !is_video_head(b"%PDF-1.7"));
}

#[test]
fn a_gate_admits_a_video_past_the_attachment_limit_within_the_budgets() {
    let root = tempfile::tempdir().unwrap();
    let reserved = Arc::new(Mutex::new(Reservations::default()));
    let mut gate = SourceGate::new(root.path(), Arc::clone(&reserved), BUDGET, true);
    gate.observe(b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00isomiso2");
    assert!(gate.admit(0, MAX_FILE_BYTES).unwrap());
    assert!(gate.admit(MAX_FILE_BYTES, MAX_FILE_BYTES + 1).unwrap());
    assert_eq!(
        reserved.lock().unwrap().held,
        (MAX_FILE_BYTES + 1).next_multiple_of(RESERVATION_SLICE)
    );
    assert!(!gate.admit(MAX_SOURCE_BYTES, MAX_SOURCE_BYTES + 1).unwrap());
    drop(gate);
    assert_eq!(
        reserved.lock().unwrap().held,
        0,
        "released when the copy ends"
    );
}

#[test]
fn the_first_oversized_slice_may_fill_the_remaining_allowance_exactly() {
    let root = tempfile::tempdir().unwrap();
    let allowance = EXPORT_ROOM_BYTES + MAX_FILE_BYTES + 1024 * 1024;
    let mut gate = SourceGate::new(root.path(), Arc::default(), allowance, true);
    gate.observe(b"\x00\x00\x00\x20ftypisom");
    assert!(gate.admit(0, MAX_FILE_BYTES).unwrap());
    assert!(
        gate.admit(MAX_FILE_BYTES, MAX_FILE_BYTES + 1024 * 1024)
            .unwrap()
    );
}

#[test]
fn sealing_an_oversized_source_does_not_spend_export_room_on_physical_blocks() {
    let root = tempfile::tempdir().unwrap();
    let logical = MAX_FILE_BYTES.next_multiple_of(RESERVATION_SLICE);
    let physical = logical + 4096;
    for additional_room in [0, physical - logical] {
        let reserved = Arc::new(Mutex::new(Reservations::default()));
        let budget = logical + EXPORT_ROOM_BYTES + additional_room;
        let mut gate = SourceGate::new(root.path(), Arc::clone(&reserved), budget, true);
        gate.observe(b"\x00\x00\x00\x20ftypisom");
        assert!(gate.admit(0, logical).unwrap());
        let result = gate.seal(logical, physical);
        if additional_room == 0 {
            assert!(matches!(result, Err(crate::OutgoingError::Budget)));
            assert_eq!(reserved.lock().unwrap().held, logical);
        } else {
            result.unwrap();
            assert_eq!(reserved.lock().unwrap().held, physical);
            let mut export = SourceReservation::new(Arc::clone(&reserved));
            assert!(
                export
                    .take(root.path(), EXPORT_ROOM_BYTES, budget, 0)
                    .unwrap()
            );
        }
        drop(gate);
        assert_eq!(reserved.lock().unwrap().held, 0);
    }
}

#[test]
fn sealing_an_oversized_source_rechecks_headroom_without_an_extra_charge() {
    let root = tempfile::tempdir().unwrap();
    let reserved = Arc::new(Mutex::new(Reservations::default()));
    let logical = MAX_FILE_BYTES.next_multiple_of(RESERVATION_SLICE);
    let budget = logical + EXPORT_ROOM_BYTES;
    let mut gate = SourceGate::new(root.path(), Arc::clone(&reserved), budget, true);
    gate.observe(b"\x00\x00\x00\x20ftypisom");
    assert!(gate.admit(0, logical).unwrap());
    let mut other = SourceReservation::new(Arc::clone(&reserved));
    assert!(other.take(root.path(), 1, budget, 0).unwrap());
    assert!(matches!(
        gate.seal(logical, logical),
        Err(crate::OutgoingError::Budget)
    ));
    drop(gate);
    assert_eq!(reserved.lock().unwrap().held, 1);
    drop(other);
    assert_eq!(reserved.lock().unwrap().held, 0);
}

#[test]
fn sealing_a_sendable_source_uses_the_full_budget_for_physical_blocks() {
    let root = tempfile::tempdir().unwrap();
    let reserved = Arc::new(Mutex::new(Reservations::default()));
    let physical = MAX_FILE_BYTES + 4096;
    let mut gate = SourceGate::new(root.path(), Arc::clone(&reserved), physical, true);
    assert!(gate.admit(0, MAX_FILE_BYTES).unwrap());
    gate.seal(MAX_FILE_BYTES, physical).unwrap();
    assert_eq!(reserved.lock().unwrap().held, physical);
    drop(gate);
    assert_eq!(reserved.lock().unwrap().held, 0);
}

#[test]
fn a_gate_refuses_anything_but_video_past_the_attachment_limit() {
    let root = tempfile::tempdir().unwrap();
    let mut gate = SourceGate::new(
        root.path(),
        Arc::new(Mutex::new(Reservations::default())),
        BUDGET,
        true,
    );
    gate.observe(b"%PDF-1.7 and more bytes here");
    assert!(gate.admit(0, MAX_FILE_BYTES).unwrap());
    assert!(!gate.admit(MAX_FILE_BYTES, MAX_FILE_BYTES + 1).unwrap());
}

#[test]
fn the_profile_budget_counts_other_copies_in_flight() {
    let reserved = Arc::new(Mutex::new(Reservations::default()));
    let root = tempfile::tempdir().unwrap();
    let limit = BUDGET;
    let mut first = SourceReservation::new(Arc::clone(&reserved));
    let mut second = SourceReservation::new(Arc::clone(&reserved));
    assert!(first.take(root.path(), MAX_SOURCE_BYTES, limit, 0).unwrap());
    assert!(
        second
            .take(root.path(), MAX_SOURCE_BYTES, limit, 0)
            .unwrap()
    );
    let mut third = SourceReservation::new(Arc::clone(&reserved));
    assert!(
        !third.take(root.path(), 1, limit, 0).unwrap(),
        "2 GiB already held"
    );
    drop(first);
    assert!(third.take(root.path(), 1, limit, 0).unwrap());
    let blobs = root.path().join("outgoing/server/account");
    fs::create_dir_all(&blobs).unwrap();
    fs::File::create(blobs.join("published"))
        .unwrap()
        .set_len(MAX_SOURCE_BYTES)
        .unwrap();
    assert!(
        !third.take(root.path(), MAX_SOURCE_BYTES, limit, 0).unwrap(),
        "published sources count too"
    );
}

#[test]
fn a_failed_disk_measurement_releases_only_its_new_claim() {
    let root = tempfile::tempdir().unwrap();
    let reserved = Arc::new(Mutex::new(Reservations::default()));
    let mut first = SourceReservation::new(Arc::clone(&reserved));
    let mut second = SourceReservation::new(Arc::clone(&reserved));
    assert!(first.take(root.path(), 20, 100, 0).unwrap());
    assert!(second.take(root.path(), 30, 100, 0).unwrap());
    assert!(
        first
            .take(&root.path().join("missing"), 10, 100, 0)
            .is_err()
    );
    assert_eq!(reserved.lock().unwrap().held, 50);
    assert!(second.take(root.path(), 50, 100, 0).unwrap());
    drop(first);
    assert_eq!(reserved.lock().unwrap().held, 80);
}

#[test]
fn an_oversized_source_leaves_export_room_at_admission() {
    let root = tempfile::tempdir().unwrap();
    let reserved = Arc::new(Mutex::new(Reservations::default()));
    let mut others = SourceReservation::new(Arc::clone(&reserved));
    let held = BUDGET - EXPORT_ROOM_BYTES - MAX_FILE_BYTES;
    assert!(others.take(root.path(), held, u64::MAX, 0).unwrap());
    let mut gate = SourceGate::new(root.path(), Arc::clone(&reserved), BUDGET, true);
    gate.observe(b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00isomiso2");
    assert!(
        gate.admit(MAX_FILE_BYTES, MAX_FILE_BYTES + 1)
            .unwrap_err()
            .kind()
            == ErrorKind::QuotaExceeded,
        "it would eat the export's room"
    );
    let mut export = SourceReservation::new(reserved);
    assert!(
        export
            .take(root.path(), EXPORT_ROOM_BYTES, BUDGET, 0)
            .unwrap()
    );
}
