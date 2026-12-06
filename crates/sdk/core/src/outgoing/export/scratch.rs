//! An export's private scratch directory: created owner-only beside the account's staging,
//! removed with everything in it when the job ends, however it ends. Its name carries this
//! run's own token (the staging copies' `temp_prefix`), so a sweep (before a job, at collection)
//! removes only what an earlier run left after a crash, never a job of this run still writing
//! or still being staged.

use crate::{AccountId, DataRoot, StorageError};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_JOB: AtomicU64 = AtomicU64::new(1);

/// One job's directory; removed on drop.
pub(super) struct ScratchJob {
    path: PathBuf,
}

impl ScratchJob {
    /// Creates a new private directory for one job of `account`, after sweeping what earlier
    /// runs left.
    pub(super) fn create(root: &Path, account: AccountId) -> Result<Self, StorageError> {
        let base = DataRoot::new(root).outgoing_scratch(account);
        sweep(&base)?;
        crate::private_fs::staging_directory(&base)?;
        let job = NEXT_JOB.fetch_add(1, Ordering::Relaxed);
        let path = base.join(format!("job{}{job}", this_run()));
        crate::private_fs::staging_directory(&path)?;
        Ok(Self { path })
    }

    #[cfg(test)]
    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    /// Where the job's result is written.
    pub(super) fn output(&self) -> PathBuf {
        self.path.join("output")
    }

    /// Where the job's work files go (two-pass logs).
    pub(super) fn work(&self) -> Result<PathBuf, StorageError> {
        let work = self.path.join("work");
        crate::private_fs::staging_directory(&work)?;
        Ok(work)
    }
}

impl Drop for ScratchJob {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.path)
            && error.kind() != ErrorKind::NotFound
        {
            log::warn!(
                "an export's scratch space was not removed: {:?}",
                error.kind()
            );
        }
    }
}

/// This run's own part of a job directory's name.
fn this_run() -> &'static str {
    crate::outgoing::files::temp_prefix()
}

/// Removes what earlier runs left under `base`; this run's jobs stay.
pub(super) fn sweep(base: &Path) -> Result<(), StorageError> {
    let ours = format!("job{}", this_run());
    let entries = match fs::read_dir(base) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with(&ours) {
            continue;
        }
        let removed = if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())
        } else {
            fs::remove_file(entry.path())
        };
        match removed {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    //! Scratch space never outlives its job, nor a crashed run.

    use super::*;
    use crate::ServerAddress;

    fn account() -> AccountId {
        let server = ServerAddress::parse("https://example.invalid")
            .unwrap()
            .id();
        AccountId::new(server, uuid::Uuid::from_u128(7))
    }

    #[test]
    fn a_job_directory_is_private_and_removed_when_done() {
        let root = tempfile::tempdir().unwrap();
        let job = ScratchJob::create(root.path(), account()).unwrap();
        fs::write(job.output(), b"partial").unwrap();
        fs::write(job.work().unwrap().join("pass.log"), b"log").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(job.path()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        let path = job.path().to_path_buf();
        drop(job);
        assert!(!path.exists());
    }

    #[test]
    fn a_sweep_leaves_this_runs_jobs_alone() {
        let root = tempfile::tempdir().unwrap();
        let first = ScratchJob::create(root.path(), account()).unwrap();
        fs::write(first.output(), b"being staged").unwrap();
        let second = ScratchJob::create(root.path(), account()).unwrap();
        sweep(&DataRoot::new(root.path()).outgoing_scratch(account())).unwrap();
        assert!(first.output().exists() && second.path().exists());
    }

    #[test]
    fn leftovers_of_a_crashed_run_are_swept_by_the_next_job() {
        let root = tempfile::tempdir().unwrap();
        let base = DataRoot::new(root.path()).outgoing_scratch(account());
        fs::create_dir_all(base.join("job-1-1/work")).unwrap();
        fs::write(base.join("job-1-1/output"), b"old").unwrap();
        let job = ScratchJob::create(root.path(), account()).unwrap();
        assert!(!base.join("job-1-1").exists());
        assert!(job.path().exists());
    }
}
