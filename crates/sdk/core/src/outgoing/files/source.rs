//! Oversized editable sources: a video too large to send as it is may still be staged, up to
//! [`MAX_SOURCE_BYTES`], so it can be trimmed or fitted under the attachment limit before Send.
//!
//! Owns the admission of those bytes: only a file whose first bytes say video (an ISO media file
//! that is not audio or a picture, or Matroska/`WebM`) may pass [`MAX_FILE_BYTES`], and all
//! oversized sources of the profile, with the scratch space exports write, stay within
//! [`MAX_PROFILE_SOURCE_BYTES`]. Leaves to `content` that such a source never reaches dispatch
//! without a prepared result under the limit, and to `files` its staging and collection.

use super::{MAX_FILE_BYTES, digest_hex};
use std::{
    fs,
    io::ErrorKind,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

/// The largest editable source the SDK stages, in bytes (1 GiB).
pub(in crate::outgoing) const MAX_SOURCE_BYTES: u64 =
    crate::outgoing::content::MAX_EDITABLE_VIDEO_BYTES;

/// What all of a profile's oversized sources and export scratch space may take, in bytes
/// (2 GiB).
pub(in crate::outgoing) const MAX_PROFILE_SOURCE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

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
    reserved: Arc<AtomicU64>,
    taken: u64,
}

impl SourceReservation {
    pub(in crate::outgoing) const fn new(reserved: Arc<AtomicU64>) -> Self {
        Self { reserved, taken: 0 }
    }

    /// Holds `bytes` more if the profile, with `on_disk` already used, stays within `limit`;
    /// false (and nothing held) otherwise. A source takes up to
    /// [`MAX_PROFILE_SOURCE_BYTES`] less one export's room, an export up to the whole budget.
    pub(in crate::outgoing) fn take(&mut self, bytes: u64, on_disk: u64, limit: u64) -> bool {
        let fits = self
            .reserved
            .try_update(Ordering::AcqRel, Ordering::Acquire, |held| {
                let after = held.checked_add(bytes)?;
                (after.checked_add(on_disk)? <= limit).then_some(after)
            })
            .is_ok();
        if fits {
            self.taken += bytes;
        }
        fits
    }
}

impl Drop for SourceReservation {
    fn drop(&mut self) {
        self.reserved.fetch_sub(self.taken, Ordering::AcqRel);
    }
}

/// Where a staging copy may pass the attachment limit: a caller's source that turns out to be a
/// video, within the source and profile limits.
pub(in crate::outgoing) struct SourceGate {
    root: std::path::PathBuf,
    head: Vec<u8>,
    on_disk: Option<u64>,
    reservation: SourceReservation,
}

impl SourceGate {
    pub(in crate::outgoing) fn new(root: &Path, reserved: Arc<AtomicU64>) -> Self {
        Self {
            root: root.to_path_buf(),
            head: Vec::with_capacity(HEAD_BYTES),
            on_disk: None,
            reservation: SourceReservation::new(reserved),
        }
    }

    /// Keeps the file's first bytes, for deciding once it grows past the attachment limit.
    pub(super) fn observe(&mut self, bytes: &[u8]) {
        let room = HEAD_BYTES.saturating_sub(self.head.len());
        self.head.extend_from_slice(&bytes[..room.min(bytes.len())]);
    }

    /// Whether the copy may grow from `before` to `after` bytes.
    pub(super) fn admit(&mut self, before: u64, after: u64) -> bool {
        if after <= MAX_FILE_BYTES {
            return true;
        }
        if after > MAX_SOURCE_BYTES || !is_video_head(&self.head) {
            return false;
        }
        let on_disk = match self.on_disk {
            Some(on_disk) => on_disk,
            None => match oversized_on_disk(&self.root) {
                Ok(on_disk) => *self.on_disk.insert(on_disk),
                Err(_) => return false,
            },
        };
        // The whole file counts once it is oversized.
        let added = if before <= MAX_FILE_BYTES {
            after
        } else {
            after - before
        };
        self.reservation
            .take(added, on_disk, MAX_PROFILE_SOURCE_BYTES - EXPORT_ROOM_BYTES)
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
        let reserved = Arc::new(AtomicU64::new(0));
        let mut gate = SourceGate::new(root.path(), Arc::clone(&reserved));
        gate.observe(b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00isomiso2");
        assert!(gate.admit(0, MAX_FILE_BYTES));
        assert!(gate.admit(MAX_FILE_BYTES, MAX_FILE_BYTES + 1));
        assert_eq!(reserved.load(Ordering::Acquire), MAX_FILE_BYTES + 1);
        assert!(!gate.admit(MAX_SOURCE_BYTES, MAX_SOURCE_BYTES + 1));
        drop(gate);
        assert_eq!(
            reserved.load(Ordering::Acquire),
            0,
            "released when the copy ends"
        );
    }

    #[test]
    fn a_gate_refuses_anything_but_video_past_the_attachment_limit() {
        let root = tempfile::tempdir().unwrap();
        let mut gate = SourceGate::new(root.path(), Arc::new(AtomicU64::new(0)));
        gate.observe(b"%PDF-1.7 and more bytes here");
        assert!(gate.admit(0, MAX_FILE_BYTES));
        assert!(!gate.admit(MAX_FILE_BYTES, MAX_FILE_BYTES + 1));
    }

    #[test]
    fn the_profile_budget_counts_other_copies_in_flight() {
        let reserved = Arc::new(AtomicU64::new(0));
        let limit = MAX_PROFILE_SOURCE_BYTES;
        let mut first = SourceReservation::new(Arc::clone(&reserved));
        let mut second = SourceReservation::new(Arc::clone(&reserved));
        assert!(first.take(MAX_SOURCE_BYTES, 0, limit));
        assert!(second.take(MAX_SOURCE_BYTES, 0, limit));
        let mut third = SourceReservation::new(Arc::clone(&reserved));
        assert!(!third.take(1, 0, limit), "2 GiB already held");
        drop(first);
        assert!(third.take(1, 0, limit));
        let on_disk = MAX_SOURCE_BYTES;
        assert!(
            !third.take(MAX_SOURCE_BYTES, on_disk, limit),
            "on disk counts too"
        );
    }

    #[test]
    fn sources_always_leave_an_exports_room() {
        let root = tempfile::tempdir().unwrap();
        let reserved = Arc::new(AtomicU64::new(0));
        let mut others = SourceReservation::new(Arc::clone(&reserved));
        let held = MAX_PROFILE_SOURCE_BYTES - EXPORT_ROOM_BYTES - MAX_FILE_BYTES;
        assert!(others.take(held, 0, u64::MAX));
        let mut gate = SourceGate::new(root.path(), Arc::clone(&reserved));
        gate.observe(b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00isomiso2");
        assert!(
            !gate.admit(MAX_FILE_BYTES, MAX_FILE_BYTES + 1),
            "it would eat the export's room"
        );
        let mut export = SourceReservation::new(reserved);
        assert!(export.take(EXPORT_ROOM_BYTES, 0, MAX_PROFILE_SOURCE_BYTES));
    }
}
