//! Oversized editable sources: a video too large to send as it is may still be staged, up to
//! [`MAX_SOURCE_BYTES`], so it can be trimmed or fitted under the attachment limit before Send.
//!
//! Owns the admission of those bytes: only a file whose first bytes say video (an ISO media file
//! that is not audio or a picture, or Matroska/`WebM`) may pass [`MAX_FILE_BYTES`], and all
//! outgoing files of the profile, with the scratch space exports write, stay within
//! the configured staging allowance. Leaves to `content` that such a source never reaches dispatch
//! without a prepared result under the limit, and to `files` its staging and collection.

use super::{
    MAX_FILE_BYTES, digest_hex,
    reservation::{Reservations, SourceReservation},
};
use std::{
    io::ErrorKind,
    path::Path,
    sync::{Arc, Mutex},
};

/// The largest editable source the SDK stages, in bytes (1 GiB).
pub(in crate::outgoing) const MAX_SOURCE_BYTES: u64 =
    crate::outgoing::content::MAX_EDITABLE_VIDEO_BYTES;

/// Check physical space and the published sources once per slice of a growing copy.
const RESERVATION_SLICE: u64 = 8 * 1024 * 1024;

/// The scratch space one export may take: its output up to a quarter past the attachment limit
/// (an encode's overshoot is measured, not cut), plus the auxiliary files allowed by the
/// exporter port. Oversized sources leave this room at admission. An export claims it at start.
pub(in crate::outgoing) const EXPORT_ROOM_BYTES: u64 =
    MAX_FILE_BYTES + MAX_FILE_BYTES / 4 + crate::MAX_EXPORT_WORK_BYTES;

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

/// Where a staging copy may pass the attachment limit: a caller's source that turns out to be a
/// video, within the source and profile limits.
pub(in crate::outgoing) struct SourceGate {
    root: std::path::PathBuf,
    head: Vec<u8>,
    budget: u64,
    pub(super) reservation: SourceReservation,
    editable_video: bool,
}

impl SourceGate {
    pub(in crate::outgoing) fn new(
        root: &Path,
        reserved: Arc<Mutex<Reservations>>,
        budget: u64,
        editable_video: bool,
    ) -> Self {
        Self {
            root: root.to_path_buf(),
            head: Vec::with_capacity(HEAD_BYTES),
            budget,
            editable_video,
            reservation: SourceReservation::new(reserved),
        }
    }

    pub(in crate::outgoing) fn for_session(
        root: &Path,
        session: &crate::Session,
        editable_video: bool,
    ) -> Self {
        Self::new(
            root,
            Arc::clone(&session.client.inner.outgoing_source_reserved),
            session.client.inner.config.disk.staging_bytes,
            editable_video,
        )
    }

    /// Physical allocation must leave the same export room as the oversized write admission.
    /// Recheck even an already-covered charge: another writer may have claimed space meanwhile.
    pub(super) fn seal(
        &mut self,
        size_bytes: u64,
        charge: u64,
    ) -> Result<(), crate::OutgoingError> {
        let oversized = size_bytes > MAX_FILE_BYTES;
        let limit = if oversized {
            self.budget.saturating_sub(EXPORT_ROOM_BYTES)
        } else {
            self.budget
        };
        let extra = charge.saturating_sub(self.reservation.taken);
        if (extra > 0 || oversized)
            && !self
                .reservation
                .take(&self.root, extra, limit, 0)
                .map_err(crate::StorageError::from)?
        {
            return Err(crate::OutgoingError::Budget);
        }
        Ok(())
    }

    /// Keeps the file's first bytes, for deciding once it grows past the attachment limit.
    pub(super) fn observe(&mut self, bytes: &[u8]) {
        let room = HEAD_BYTES.saturating_sub(self.head.len());
        self.head.extend_from_slice(&bytes[..room.min(bytes.len())]);
    }

    /// Whether the copy may grow from `before` to `after` bytes.
    pub(super) fn admit(&mut self, before: u64, after: u64) -> std::io::Result<bool> {
        if after > MAX_SOURCE_BYTES
            || (after > MAX_FILE_BYTES && (!self.editable_video || !is_video_head(&self.head)))
        {
            return Ok(false);
        }

        let limit = if after > MAX_FILE_BYTES {
            self.budget.saturating_sub(EXPORT_ROOM_BYTES)
        } else {
            self.budget
        };
        if after <= self.reservation.taken && !(before <= MAX_FILE_BYTES && after > MAX_FILE_BYTES)
        {
            return Ok(true);
        }
        // Crossing the send limit applies a stricter profile ceiling. Do not reserve
        // speculative bytes in the next class before the input actually reaches it.
        let ceiling = if after <= MAX_FILE_BYTES {
            MAX_FILE_BYTES
        } else {
            MAX_SOURCE_BYTES
        };
        let target = after.next_multiple_of(RESERVATION_SLICE).min(ceiling);
        let bytes = target - self.reservation.taken;
        match self
            .reservation
            .take(&self.root, bytes, limit, target - before)
        {
            Ok(true) => return Ok(true),
            Ok(false) => {}
            Err(error) if error.kind() == ErrorKind::StorageFull => {}
            Err(error) => return Err(error),
        }
        // A short final slice may fit the allowance or available filesystem headroom.
        // Include the whole allocation block before allowing even a one-byte write.
        let block = fs2::allocation_granularity(&self.root)?.max(1);
        let rounded = after
            .checked_next_multiple_of(block)
            .ok_or(ErrorKind::InvalidData)?;
        let exact = rounded.saturating_sub(self.reservation.taken);
        if self
            .reservation
            .take(&self.root, exact, limit, rounded - before)?
        {
            Ok(true)
        } else {
            Err(ErrorKind::QuotaExceeded.into())
        }
    }
}

/// The path of a staged blob, for an exporter to read; never stored or shown.
pub(in crate::outgoing) fn blob_path(directory: &Path, digest: &[u8; 32]) -> std::path::PathBuf {
    directory.join(digest_hex(digest))
}

#[cfg(test)]
mod tests;
