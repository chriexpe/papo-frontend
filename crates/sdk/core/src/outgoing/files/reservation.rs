//! Profile-wide admission of private outgoing files. An in-flight path is charged by its
//! reservation, then by its published file. SQLite references to that path use no extra bytes.

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

/// Disk space left for SQLite commits and recovery, in bytes.
const FREE_SPACE_FLOOR: u64 = 32 * 1024 * 1024;

/// Shared by copies, transforms, recordings and export jobs of every account in the profile.
#[derive(Default)]
pub(crate) struct Reservations {
    pub(super) held: u64,
    active: HashSet<PathBuf>,
    revision: u64,
    // Collection can reduce this upper bound. A tight admission always remeasures.
    published: Option<u64>,
}

/// A copy's private temporary path or an export's private scratch directory.
pub(in crate::outgoing) struct SourceReservation {
    pool: Arc<Mutex<Reservations>>,
    path: Option<PathBuf>,
    pub(super) taken: u64,
}

impl SourceReservation {
    pub(in crate::outgoing) fn new(pool: Arc<Mutex<Reservations>>) -> Self {
        Self {
            pool,
            path: None,
            taken: 0,
        }
    }

    /// Called on an empty, newly created file/directory before any bytes are written.
    pub(in crate::outgoing) fn track(&mut self, path: &Path) {
        let mut pool = self.pool.lock().unwrap_or_else(PoisonError::into_inner);
        pool.active.insert(path.to_owned());
        pool.revision += 1;
        self.path = Some(path.to_owned());
    }

    /// Reserves additional bytes before writing. A cold or tight admission measures disk
    /// outside the mutex. A publication, teardown or change of active paths invalidates an
    /// overlapping scan. Other writers' growth is accounted at the final claim.
    pub(in crate::outgoing) fn take(
        &mut self,
        root: &Path,
        bytes: u64,
        limit: u64,
        unwritten: u64,
    ) -> io::Result<bool> {
        loop {
            let (revision, scan) = {
                let pool = self.pool.lock().unwrap_or_else(PoisonError::into_inner);
                let Some(remaining) = limit
                    .checked_sub(pool.held)
                    .and_then(|n| n.checked_sub(bytes))
                else {
                    return Ok(false);
                };
                let scan = pool
                    .published
                    .is_none_or(|n| n > remaining)
                    .then(|| pool.active.clone());
                (pool.revision, scan)
            };
            let measured = scan
                .as_ref()
                .map(|active| inactive_bytes(&root.join("outgoing"), active))
                .transpose()?;
            let available = fs2::available_space(root)?;
            let mut pool = self.pool.lock().unwrap_or_else(PoisonError::into_inner);
            if pool.revision != revision {
                continue;
            }
            if let Some(measured) = measured {
                pool.published = Some(measured);
            }
            let Some(after) = pool.held.checked_add(bytes) else {
                return Ok(false);
            };
            if after > limit || pool.published.is_none_or(|used| used > limit - after) {
                return Ok(false);
            }
            // Other writers may not have started writing their claims. Our previous slices
            // have already been written and are reflected in the filesystem's free count.
            let needed = FREE_SPACE_FLOOR
                .saturating_add(unwritten)
                .saturating_add(pool.held - self.taken);
            if available < needed {
                return Err(io::ErrorKind::StorageFull.into());
            }
            pool.held = after;
            self.taken += bytes;
            return Ok(true);
        }
    }

    /// Rename a sealed file and transfer the physical charge as one change to the inventory.
    /// Hashing, fsync and filesystem scans run outside this short lock.
    pub(super) fn publish(
        &mut self,
        temp: &Path,
        final_path: &Path,
        charge: u64,
    ) -> io::Result<()> {
        let mut pool = self.pool.lock().unwrap_or_else(PoisonError::into_inner);
        fs::rename(temp, final_path)?;
        // An export owns its whole scratch directory, whose remaining work files become
        // visible to the inventory on promotion. A copy owns only the renamed file.
        pool.published = if self.path.as_deref() == Some(temp) {
            pool.published.and_then(|n| n.checked_add(charge))
        } else {
            None
        };
        pool.held -= self.taken;
        self.taken = 0;
        if let Some(path) = self.path.take() {
            pool.active.remove(&path);
        }
        pool.revision += 1;
        Ok(())
    }
}

impl Drop for SourceReservation {
    fn drop(&mut self) {
        let mut pool = self.pool.lock().unwrap_or_else(PoisonError::into_inner);
        pool.held -= self.taken;
        if let Some(path) = self.path.take() {
            pool.active.remove(&path);
            // Include any bytes left by an unsuccessful unlink on the next admission.
            pool.published = None;
        }
        pool.revision += 1;
    }
}

/// Durable blobs and any abandoned temporary/scratch files still consume capacity until swept.
/// Ignore entries concurrently removed by collection. Never follow a symlink outside the profile.
fn inactive_bytes(dir: &Path, active: &HashSet<PathBuf>) -> io::Result<u64> {
    let entries = match fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        result => result?,
    };
    let mut total = 0u64;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if active.contains(&path) {
            continue;
        }
        let meta = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            result => result?,
        };
        let bytes = if meta.is_dir() {
            inactive_bytes(&path, active)?
        } else if meta.is_file() {
            charge(&path, &meta)?
        } else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        total = total.saturating_add(bytes);
    }
    Ok(total)
}

/// Account at least the content length (including sparse or compressed inputs) and any
/// extra allocation for filesystem blocks. Diagnostics reports the actual allocation.
#[cfg(unix)]
pub(super) fn charge(_: &Path, meta: &fs::Metadata) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt;
    Ok(meta.len().max(
        meta.blocks()
            .checked_mul(512)
            .ok_or(io::ErrorKind::InvalidData)?,
    ))
}

#[cfg(not(unix))]
pub(super) fn charge(path: &Path, meta: &fs::Metadata) -> io::Result<u64> {
    match fs::File::open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        result => Ok(meta.len().max(fs2::FileExt::allocated_size(&result?)?)),
    }
}
