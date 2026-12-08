//! Sync and publish one sealed temporary file in the account's content-addressed store.
//! Export outputs are SDK-owned scratch files, so they can be cleaned, verified and promoted
//! without a second output allocation.

use super::{
    MAX_FILE_BYTES, Reference, SourceReservation, digest_hex, ensure_account_directories,
    existing_matches, reservation, verify,
};
use crate::{
    AccountId, ClientError, ExportError, ExportFailure, MediaContainer, OutgoingError,
    StorageError, av_containers,
};
use std::{fs, io::BufReader, path::Path};

/// The caller has synced the bytes. Hold its account pin and publication lock until durable.
pub(super) fn publish<P>(
    root: &Path,
    directory: &Path,
    temp: &Path,
    reference: Reference,
    reservation: &mut SourceReservation,
    charge: u64,
    pin: impl FnOnce(&str) -> P,
) -> Result<P, StorageError> {
    let name = digest_hex(&reference.digest);
    let final_path = directory.join(&name);
    let published = pin(&name);
    if existing_matches(&final_path, reference.digest, reference.size_bytes)? {
        fs::remove_file(temp)?;
    } else {
        #[cfg(windows)]
        if fs::symlink_metadata(&final_path).is_ok() {
            fs::remove_file(&final_path)?;
        }
        reservation.publish(temp, &final_path, charge)?;
    }
    #[cfg(unix)]
    super::sync_directories(root, directory)?;
    #[cfg(not(unix))]
    let _ = root;
    Ok(published)
}

pub(in crate::outgoing) fn promote_export<P>(
    root: &Path,
    account: AccountId,
    path: &Path,
    anonymize: bool,
    reservation: &mut SourceReservation,
    mut cancelled: impl FnMut() -> bool,
    pin: impl FnOnce(&str) -> P,
) -> Result<(Reference, P), OutgoingError> {
    if cancelled() {
        return Err(ClientError::Closed.into());
    }
    let meta = fs::symlink_metadata(path).map_err(StorageError::from)?;
    if !meta.is_file() {
        return Err(StorageError::InvalidState.into());
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(ExportError::Failed(ExportFailure::OverLimit).into());
    }
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(StorageError::from)?;
    // A platform exporter must create its own output. Fail closed even if it returned a
    // hard link to the staged original or another private file.
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if file.metadata().map_err(StorageError::from)?.nlink() != 1 {
            return Err(StorageError::InvalidState.into());
        }
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(StorageError::from)?;
    }
    #[cfg(windows)]
    if winapi_util::file::information(&file)
        .map_err(StorageError::from)?
        .number_of_links()
        != 1
    {
        return Err(StorageError::InvalidState.into());
    }

    let container = av_containers::recognise(&mut file)?
        .filter(|kind| matches!(kind, MediaContainer::Mp4 | MediaContainer::Matroska))
        .ok_or(ExportError::Failed(ExportFailure::BadOutput))?;
    let check = if anonymize {
        av_containers::clean_private_export(container, &mut file)?;
        av_containers::Check::Privacy
    } else {
        av_containers::Check::Structure
    };
    av_containers::verify(container, &mut BufReader::new(&mut file), check)?;
    let (digest, size_bytes) =
        verify::hash_file(&mut file, MAX_FILE_BYTES, &mut cancelled)?.ok_or(ClientError::Closed)?;
    let reference = Reference { digest, size_bytes };
    file.sync_all().map_err(StorageError::from)?;
    let charge = reservation::charge(path, &file.metadata().map_err(StorageError::from)?)
        .map_err(StorageError::from)?;
    if charge > reservation.taken {
        return Err(OutgoingError::Budget);
    }
    drop(file);
    let directory = ensure_account_directories(root, account)?;
    let held = publish(root, &directory, path, reference, reservation, charge, pin)?;
    Ok((reference, held))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_link_to_the_original_is_refused_before_anonymizing_it() {
        let root = tempfile::tempdir().unwrap();
        let account = AccountId::new(
            crate::ServerAddress::parse("https://example.invalid")
                .unwrap()
                .id(),
            uuid::Uuid::from_u128(1),
        );
        let original = root.path().join("original");
        let source = include_bytes!("../../av_containers/testdata/tagged.mp4");
        fs::File::create(&original)
            .unwrap()
            .write_all(source)
            .unwrap();
        let output = root.path().join("output");
        fs::hard_link(&original, &output).unwrap();
        let mut reservation = SourceReservation::new(std::sync::Arc::default());
        let result = promote_export(
            root.path(),
            account,
            &output,
            true,
            &mut reservation,
            || false,
            |_| panic!("published an aliased output"),
        );
        assert!(matches!(
            result,
            Err(OutgoingError::Storage(StorageError::InvalidState))
        ));
        assert_eq!(fs::read(&original).unwrap(), source);
    }
}
