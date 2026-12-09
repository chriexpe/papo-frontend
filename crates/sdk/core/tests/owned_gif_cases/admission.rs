//! Refusal and cancellation never publish a partial favorite or retire an earlier owner.

use super::*;
use papo_sdk::OwnedGifError;

#[test]
fn ordinary_physical_pressure_refuses_acquisition_without_evicting_an_owned_favorite() -> Result {
    let mut f = Fixture::new(Config::default())?;
    let (account, original) = f.run(async {
        let (session, _, _) = accounts(&f).await?;
        let original = acquire(&f, &session, 41, false).await?;
        Ok::<_, Box<dyn std::error::Error>>((session.account(), original))
    })??;
    f.config.disk.bytes = 1;
    f.reopen()?;
    f.run(async {
        let session = f.client().handle().wait_for_session(account).await?;
        fixture::online(&session).await?;
        let candidate = source(&f, &[&session], 42, false).await?;
        assert!(matches!(
            session.expressions().acquire_owned_gif(candidate, "too-much.gif".into()).await,
            Err(OwnedGifError::Capacity { budget_bytes: 1, allocated_bytes }) if allocated_bytes > 1
        ));
        assert_eq!(
            session.expressions().snapshot().await?.favorite_owned_gifs,
            [original.clone()]
        );
        session.media().clear_cache().await?;
        assert!(f.client().handle().trim_disk().await?.pressure);
        assert_eq!(read(&session, &original).await?, gif(41));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn canceled_or_removed_accounts_cannot_publish_a_late_owned_favorite() -> Result {
    for removed in [false, true] {
        let f = Fixture::new(Config::default())?;
        f.run(async {
            let (session, other, _) = accounts(&f).await?;
            let candidate = source(&f, &[&session], 43, false).await?;
            let mut hold = f.server().hold_next_rest("GET", &path(&candidate)).await?;
            let expressions = session.expressions();
            let request = tokio::spawn(async move {
                expressions
                    .acquire_owned_gif(candidate, "late.gif".into())
                    .await
            });
            hold.wait_started().await?;
            if removed {
                f.client()
                    .handle()
                    .remove_account(session.account())
                    .await?;
                assert!(request.await?.is_err());
            } else {
                request.abort();
                assert!(request.await.unwrap_err().is_cancelled());
            }
            hold.release();
            // A subsequent successful request joins the same acquisition-slot and FULL-writer
            // owners; the late earlier response must not become a second accepted favorite.
            let survivor = if removed { &other } else { &session };
            let saved = acquire(&f, survivor, 44, false).await?;
            assert_eq!(
                survivor.expressions().snapshot().await?.favorite_owned_gifs,
                [saved]
            );
            Ok::<_, Box<dyn std::error::Error>>(())
        })??;
        f.finish()?;
    }
    Ok(())
}

#[test]
fn validation_rejects_truncated_or_non_gif_bytes_before_publishing_metadata() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _, _) = accounts(&f).await?;
        for (index, bytes) in [b"GIF89a".to_vec(), b"ordinary text".to_vec()]
            .into_iter()
            .enumerate()
        {
            let candidate = OwnedGifSource::Attachment(id(3_000 + u128::try_from(index)?));
            f.server()
                .set_encoded_media(EncodedMedia {
                    path: path(&candidate),
                    bytes,
                    users: BTreeSet::from([session.account().user().to_string()]),
                    etag: None,
                    status: 200,
                    content_range: None,
                    ranges: false,
                })
                .await?;
            assert!(
                session
                    .expressions()
                    .acquire_owned_gif(candidate, "misleading.gif".into())
                    .await
                    .is_err()
            );
        }
        assert!(matches!(
            session
                .expressions()
                .acquire_owned_gif(OwnedGifSource::Attachment(Uuid::nil()), String::new())
                .await,
            Err(OwnedGifError::InvalidInput)
        ));
        assert!(
            session
                .expressions()
                .snapshot()
                .await?
                .favorite_owned_gifs
                .is_empty()
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
