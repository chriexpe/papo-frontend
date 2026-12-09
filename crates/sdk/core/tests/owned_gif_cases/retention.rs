//! Ordinary cache loss never retires FULL-owned bytes; account authority remains separate.

use super::*;
use sha2::{Digest, Sha256};
use std::{fs::File, time::SystemTime};

#[test]
fn uploaded_and_relayed_gifs_survive_source_loss_cache_clear_index_rebuild_and_orphans() -> Result {
    let mut f = Fixture::new(Config::default())?;
    let (account, saved) = f.run(async {
        let (session, _, _) = accounts(&f).await?;
        let mut saved = Vec::new();
        for (tint, relay) in [(17, false), (18, true)] {
            let source = source(&f, &[&session], tint, relay).await?;
            let owned = session
                .expressions()
                .acquire_owned_gif(source.clone(), "original.gif".into())
                .await?;
            assert_eq!(owned.size_bytes, u64::try_from(gif(tint).len())?);
            assert_eq!((owned.width, owned.height, owned.animated), (1, 1, false));
            deny(&f, &source).await?;
            saved.push((owned, tint));
        }
        session.media().clear_cache().await?;
        f.client().handle().trim_disk().await?;
        f.server().take_media_observations().await;
        for (owned, tint) in &saved {
            assert_eq!(read(&session, owned).await?, gif(*tint));
        }
        assert!(f.server().take_media_observations().await.is_empty());
        Ok::<_, Box<dyn std::error::Error>>((session.account(), saved))
    })??;
    f.close_client()?;
    let root = papo_sdk::DataRoot::new(f.profile.path());
    // The rebuildable index is deliberately gone. Durable ownership must not depend on it.
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut name = root.media_index().into_os_string();
        name.push(suffix);
        match std::fs::remove_file(std::path::PathBuf::from(name)) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    for (_, tint) in &saved {
        let digest: [u8; 32] = Sha256::digest(gif(*tint)).into();
        File::options()
            .write(true)
            .open(root.media_content(&digest))?
            .set_times(std::fs::FileTimes::new().set_modified(SystemTime::UNIX_EPOCH))?;
    }
    f.reopen()?;
    f.run(async {
        let session = f.client().handle().wait_for_session(account).await?;
        fixture::online(&session).await?;
        session.media().collect_orphans().await?;
        session.media().clear_cache().await?;
        for (owned, tint) in &saved {
            assert_eq!(read(&session, owned).await?, gif(*tint));
        }
        assert_eq!(
            session
                .expressions()
                .snapshot()
                .await?
                .favorite_owned_gifs
                .len(),
            2
        );
        assert!(
            f.server().take_media_observations().await.is_empty(),
            "owned reads never re-fetch the lost original"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn physical_dedup_does_not_share_account_authority_or_lose_the_other_owners_bytes() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (first, other, _) = accounts(&f).await?;
        let source = source(&f, &[&first, &other], 25, false).await?;
        let a = first
            .expressions()
            .acquire_owned_gif(source.clone(), "a.gif".into())
            .await?;
        let before = f.client().handle().disk_usage().await?.media_bytes;
        assert!(before > 0);
        assert!(
            other
                .media()
                .fetch(MediaSource::OwnedGif(a.id))
                .await
                .is_err()
        );
        let b = other
            .expressions()
            .acquire_owned_gif(source, "b.gif".into())
            .await?;
        assert_ne!(a.id, b.id);
        assert_eq!(
            f.client().handle().disk_usage().await?.media_bytes,
            before,
            "same encoded file is charged once"
        );
        f.client().handle().remove_account(first.account()).await?;
        assert!(
            first
                .media()
                .fetch(MediaSource::OwnedGif(a.id))
                .await
                .is_err()
        );
        assert_eq!(read(&other, &b).await?, gif(25));
        other.media().clear_cache().await?;
        f.client().handle().remove_account(other.account()).await?;
        assert_eq!(f.client().handle().disk_usage().await?.media_bytes, 0);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn damaged_owned_bytes_fail_closed_without_fetching_the_original_again() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _, _) = accounts(&f).await?;
        let owned = acquire(&f, &session, 26, false).await?;
        f.server().take_media_observations().await;
        let digest: [u8; 32] = Sha256::digest(gif(26)).into();
        let path = papo_sdk::DataRoot::new(f.profile.path()).media_content(&digest);
        std::fs::write(path, b"truncated")?;
        assert!(
            session
                .media()
                .fetch(MediaSource::OwnedGif(owned.id))
                .await
                .is_err()
        );
        assert!(
            session
                .expressions()
                .select_owned_gif(owned.id)
                .await
                .is_err()
        );
        assert!(f.server().take_media_observations().await.is_empty());
        assert_eq!(
            session.expressions().snapshot().await?.favorite_owned_gifs,
            [owned]
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
