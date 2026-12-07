//! Physical allocation measured once per encountered file; payload sizes and separate-pass subtraction are excluded.

use super::{DiskBudget, DiskError, DiskReport};
use crate::DataRoot;
use std::{fs, path::Path};

pub(super) fn measure(root: &DataRoot, budget: DiskBudget) -> Result<DiskReport, DiskError> {
    let mut report = DiskReport {
        budget_bytes: budget.bytes,
        staging_budget_bytes: budget.staging_bytes,
        ..DiskReport::default()
    };
    for name in [".lock", ".private-acl-v1"] {
        add(
            &mut report.profile_bytes,
            allocation(&root.path().join(name))?.0,
        )?;
    }
    report.database_bytes = database(&root.state())?;
    walk(&root.path().join("cache"), &mut |_, bytes, _| {
        add(&mut report.database_bytes, bytes)
    })?;
    let media = root.path().join("media");
    walk(&media, &mut |path, bytes, _| {
        if path.parent() == Some(media.as_path())
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| {
                    [
                        "index.sqlite",
                        "index.sqlite-wal",
                        "index.sqlite-shm",
                        "index.sqlite-journal",
                    ]
                    .contains(&name)
                })
        {
            add(&mut report.database_bytes, bytes)
        } else {
            add(&mut report.media_bytes, bytes)
        }
    })?;
    let outgoing = root.path().join("outgoing");
    walk(&outgoing, &mut |path, bytes, len| {
        // Published sendable blobs share their digest namespace with durable outbox rows.
        // Only oversized originals, active temp files and export work are strictly transient.
        if len > crate::MAX_ATTACHMENT_BYTES
            || path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with(".tmp-"))
            || path
                .strip_prefix(&outgoing)
                .ok()
                .and_then(|path| path.components().nth(1))
                .is_some_and(|account| account.as_os_str().to_string_lossy().ends_with("-export"))
        {
            add(&mut report.staging_bytes, bytes)?;
        }
        add(&mut report.outgoing_bytes, bytes)
    })?;
    report.update_pressure()?;
    Ok(report)
}

pub(super) fn database(path: &Path) -> Result<u64, DiskError> {
    let mut bytes = 0;
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut name = path.as_os_str().to_os_string();
        name.push(suffix);
        add(&mut bytes, allocation(Path::new(&name))?.0)?;
    }
    Ok(bytes)
}

fn add(total: &mut u64, bytes: u64) -> Result<(), DiskError> {
    *total = total.checked_add(bytes).ok_or(DiskError::Measurement)?;
    Ok(())
}

#[cfg(unix)]
fn allocation(path: &Path) -> Result<(u64, u64), DiskError> {
    use std::os::unix::fs::MetadataExt;
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => metadata
            .blocks()
            .checked_mul(512)
            .map(|n| (n, metadata.len()))
            .ok_or(DiskError::Measurement),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok((0, 0)),
        Ok(_) | Err(_) => Err(DiskError::Measurement),
    }
}

#[cfg(not(unix))]
fn allocation(path: &Path) -> Result<(u64, u64), DiskError> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok((0, 0)),
        Err(_) => return Err(DiskError::Measurement),
    };
    Ok((
        fs2::FileExt::allocated_size(&file).map_err(|_| DiskError::Measurement)?,
        file.metadata().map_err(|_| DiskError::Measurement)?.len(),
    ))
}

fn walk(
    path: &Path,
    visit: &mut impl FnMut(&Path, u64, u64) -> Result<(), DiskError>,
) -> Result<(), DiskError> {
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(DiskError::Measurement),
    };
    for entry in entries {
        let entry = entry.map_err(|_| DiskError::Measurement)?;
        let kind = match entry.file_type() {
            Ok(kind) => kind,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(DiskError::Measurement),
        };
        if kind.is_symlink() {
            return Err(DiskError::Measurement);
        }
        if kind.is_dir() {
            walk(&entry.path(), visit)?;
        } else {
            let path = entry.path();
            let (bytes, len) = allocation(&path)?;
            visit(&path, bytes, len)?;
        }
    }
    Ok(())
}
