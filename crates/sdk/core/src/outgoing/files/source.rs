//! Oversized editable sources: a video too large to send as it is may still be staged, up to
//! [`MAX_SOURCE_BYTES`], so it can be trimmed or fitted under the attachment limit before Send.
//!
//! Owns the admission of those bytes: only a file whose first bytes say video (an ISO media file
//! that is not audio or a picture, or Matroska/`WebM`) may pass [`MAX_FILE_BYTES`], and all
//! oversized sources of the profile, with the scratch space exports write, stay within
//! the configured staging allowance. Leaves to `content` that such a source never reaches dispatch
//! without a prepared result under the limit, and to `files` its staging and collection.

use super::{MAX_FILE_BYTES, digest_hex};
use std::{
    fs,
    io::ErrorKind,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
};

/// The largest editable source the SDK stages, in bytes (1 GiB).
pub(in crate::outgoing) const MAX_SOURCE_BYTES: u64 =
    crate::outgoing::content::MAX_EDITABLE_VIDEO_BYTES;

/// Leave space for SQLite commits and recovery while writing large files.
const FREE_SPACE_FLOOR: u64 = 32 * 1024 * 1024;
/// Check physical space and the published sources once per slice of a growing copy.
const RESERVATION_SLICE: u64 = 8 * 1024 * 1024;

/// The scratch space one export may take: its output up to a quarter past the attachment limit
/// (an encode's overshoot is measured, not cut), and its work files. Sources leave this much of
/// the profile's budget free, so an export always has room.
pub(in crate::outgoing) const EXPORT_ROOM_BYTES: u64 =
    MAX_FILE_BYTES + MAX_FILE_BYTES / 4 + 32 * 1024 * 1024;

/// How many leading bytes [`is_video_head`] needs: an ISO media brand after a 64-bit box size.
pub(super) const HEAD_BYTES: usize = 24;

/// ISO media brands of audio-only files (M4A and kin) and of pictures (HEIF, AVIF): never
/// oversized sources.
const NOT_VIDEO_BRANDS: [&[u8; 4]; 14] = [
    b"M4A ", b"M4B ", b"M4P ", b"F4A ", b"avif", b"avis", b"heic", b"heix", b"hevc", b"hevx",
    b"heim", b"heis", b"mif1", b"msf1",
];

/// Whether a file starting with `head` is a video container the SDK can trim or fit: an ISO
/// media file (MP4, MOV, 3GP) whose brand isn't audio or a picture, or Matroska/`WebM`.
pub(super) fn is_video_head(head: &[u8]) -> bool {
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return true;
    }
    if head.get(4..8) != Some(b"ftyp") {
        return false;
    }
    let Some(size) = head
        .get(..4)
        .and_then(|size| <[u8; 4]>::try_from(size).ok())
    else {
        return false;
    };
    // A box size of 1 means a 64-bit size follows, then the brand.
    let brand_at = if u32::from_be_bytes(size) == 1 { 16 } else { 8 };
    head.get(brand_at..brand_at + 4)
        .is_some_and(|brand| !NOT_VIDEO_BRANDS.iter().any(|not| brand == not.as_slice()))
}

/// Bytes the profile's oversized sources already hold on disk: every staged blob over the
/// attachment limit, in every account.
pub(in crate::outgoing) fn oversized_on_disk(root: &Path) -> std::io::Result<u64> {
    let mut total: u64 = 0;
    let servers = match fs::read_dir(root.join("outgoing")) {
        Ok(servers) => servers,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    for server in servers {
        let server = server?;
        if !server.file_type()?.is_dir() {
            continue;
        }
        for account in fs::read_dir(server.path())? {
            let account = account?;
            let name = account.file_name();
            // Scratch space is counted by its reservations, not here.
            if !account.file_type()?.is_dir() || name.to_string_lossy().ends_with("-export") {
                continue;
            }
            for blob in fs::read_dir(account.path())? {
                let blob = blob?;
                // A copy still being written is counted by its reservation.
                if blob.file_name().to_string_lossy().starts_with(".tmp-") {
                    continue;
                }
                let metadata = blob.metadata()?;
                if metadata.is_file() && metadata.len() > MAX_FILE_BYTES {
                    total = total.saturating_add(metadata.len());
                }
            }
        }
    }
    Ok(total)
}

/// Bytes held against the profile's source budget while they are written, released on drop.
pub(in crate::outgoing) struct SourceReservation {
    reserved: Arc<Mutex<u64>>,
    taken: u64,
}

impl SourceReservation {
    pub(in crate::outgoing) const fn new(reserved: Arc<Mutex<u64>>) -> Self {
        Self { reserved, taken: 0 }
    }

    /// Claim before scanning, so later writers count these bytes even if they start during
    /// the scan. Earlier writers were either already published or in `held_at_claim`.
    /// Overlap with a rename can conservatively count one source twice for this attempt.
    pub(in crate::outgoing) fn take(
        &mut self,
        root: &Path,
        bytes: u64,
        limit: u64,
        unwritten: u64,
    ) -> std::io::Result<bool> {
        let mut claim = Self::new(Arc::clone(&self.reserved));
        let held_at_claim = {
            let mut held = self.reserved.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(after) = held.checked_add(bytes).filter(|after| *after <= limit) else {
                return Ok(false);
            };
            *held = after;
            claim.taken = bytes;
            after
        };
        let published = oversized_on_disk(root)?;
        if held_at_claim > limit.saturating_sub(published) {
            return Ok(false);
        }
        // Other writers may not yet have written any of the space they claimed. Our own
        // previous slices have already been written and are reflected by the filesystem.
        let other_claims = held_at_claim - bytes - self.taken;
        let headroom = FREE_SPACE_FLOOR
            .saturating_add(unwritten)
            .saturating_add(other_claims);
        if fs2::available_space(root)? < headroom {
            return Err(ErrorKind::StorageFull.into());
        }
        self.taken += std::mem::take(&mut claim.taken);
        Ok(true)
    }
}

impl Drop for SourceReservation {
    fn drop(&mut self) {
        *self.reserved.lock().unwrap_or_else(PoisonError::into_inner) -= self.taken;
    }
}

/// Where a staging copy may pass the attachment limit: a caller's source that turns out to be a
/// video, within the source and profile limits.
pub(in crate::outgoing) struct SourceGate {
    root: std::path::PathBuf,
    head: Vec<u8>,
    budget: u64,
    reservation: SourceReservation,
}

impl SourceGate {
    pub(in crate::outgoing) fn new(root: &Path, reserved: Arc<Mutex<u64>>, budget: u64) -> Self {
        Self {
            root: root.to_path_buf(),
            head: Vec::with_capacity(HEAD_BYTES),
            budget,
            reservation: SourceReservation::new(reserved),
        }
    }

    /// Keeps the file's first bytes, for deciding once it grows past the attachment limit.
    pub(super) fn observe(&mut self, bytes: &[u8]) {
        let room = HEAD_BYTES.saturating_sub(self.head.len());
        self.head.extend_from_slice(&bytes[..room.min(bytes.len())]);
    }

    /// Whether the copy may grow from `before` to `after` bytes.
    pub(super) fn admit(&mut self, before: u64, after: u64) -> std::io::Result<bool> {
        if after <= MAX_FILE_BYTES {
            return Ok(true);
        }
        if after > MAX_SOURCE_BYTES || !is_video_head(&self.head) {
            return Ok(false);
        }
        if after <= self.reservation.taken {
            return Ok(true);
        }
        let limit = self.budget.saturating_sub(EXPORT_ROOM_BYTES);
        let target = after
            .next_multiple_of(RESERVATION_SLICE)
            .min(MAX_SOURCE_BYTES);
        let bytes = target - self.reservation.taken;
        if self
            .reservation
            .take(&self.root, bytes, limit, target - before)?
        {
            return Ok(true);
        }
        // A last short slice can still fit exactly at the configured limit.
        let exact = after - self.reservation.taken;
        self.reservation
            .take(&self.root, exact, limit, after - before)
    }
}

/// The path of a staged blob, for an exporter to read; never stored or shown.
pub(in crate::outgoing) fn blob_path(directory: &Path, digest: &[u8; 32]) -> std::path::PathBuf {
    directory.join(digest_hex(digest))
}

#[cfg(test)]
mod tests {
    //! Only video may grow past the attachment limit, and never past the profile's budget.

    use super::*;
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
        let reserved = Arc::new(Mutex::new(0));
        let mut gate = SourceGate::new(root.path(), Arc::clone(&reserved), BUDGET);
        gate.observe(b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00isomiso2");
        assert!(gate.admit(0, MAX_FILE_BYTES).unwrap());
        assert!(gate.admit(MAX_FILE_BYTES, MAX_FILE_BYTES + 1).unwrap());
        assert_eq!(
            *reserved.lock().unwrap(),
            (MAX_FILE_BYTES + 1).next_multiple_of(RESERVATION_SLICE)
        );
        assert!(!gate.admit(MAX_SOURCE_BYTES, MAX_SOURCE_BYTES + 1).unwrap());
        drop(gate);
        assert_eq!(*reserved.lock().unwrap(), 0, "released when the copy ends");
    }

    #[test]
    fn a_gate_refuses_anything_but_video_past_the_attachment_limit() {
        let root = tempfile::tempdir().unwrap();
        let mut gate = SourceGate::new(root.path(), Arc::new(Mutex::new(0)), BUDGET);
        gate.observe(b"%PDF-1.7 and more bytes here");
        assert!(gate.admit(0, MAX_FILE_BYTES).unwrap());
        assert!(!gate.admit(MAX_FILE_BYTES, MAX_FILE_BYTES + 1).unwrap());
    }

    #[test]
    fn the_profile_budget_counts_other_copies_in_flight() {
        let reserved = Arc::new(Mutex::new(0));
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
        let reserved = Arc::new(Mutex::new(0));
        let mut first = SourceReservation::new(Arc::clone(&reserved));
        let mut second = SourceReservation::new(Arc::clone(&reserved));
        assert!(first.take(root.path(), 20, 100, 0).unwrap());
        assert!(second.take(root.path(), 30, 100, 0).unwrap());
        assert!(
            first
                .take(&root.path().join("missing"), 10, 100, 0)
                .is_err()
        );
        assert_eq!(*reserved.lock().unwrap(), 50);
        assert!(second.take(root.path(), 50, 100, 0).unwrap());
        drop(first);
        assert_eq!(*reserved.lock().unwrap(), 80);
    }

    #[test]
    fn sources_always_leave_an_exports_room() {
        let root = tempfile::tempdir().unwrap();
        let reserved = Arc::new(Mutex::new(0));
        let mut others = SourceReservation::new(Arc::clone(&reserved));
        let held = BUDGET - EXPORT_ROOM_BYTES - MAX_FILE_BYTES;
        assert!(others.take(root.path(), held, u64::MAX, 0).unwrap());
        let mut gate = SourceGate::new(root.path(), Arc::clone(&reserved), BUDGET);
        gate.observe(b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00isomiso2");
        assert!(
            !gate.admit(MAX_FILE_BYTES, MAX_FILE_BYTES + 1).unwrap(),
            "it would eat the export's room"
        );
        let mut export = SourceReservation::new(reserved);
        assert!(
            export
                .take(root.path(), EXPORT_ROOM_BYTES, BUDGET, 0)
                .unwrap()
        );
    }
}
