//! Disk first, one download per representation, and the fence against downloads an
//! invalidation overtook.

use super::*;
use std::time::Duration;

/// Installs `count` authorized attachments from `first` and returns their sources.
async fn attachments(
    f: &Fixture,
    session: &Session,
    first: u128,
    count: u128,
) -> Result<Vec<MediaSource>> {
    let mut sources = Vec::new();
    for n in first..first + count {
        let id = Uuid::from_u128(n);
        f.server()
            .set_encoded_media(encoded(
                format!("/attachments/{id}"),
                BTreeSet::from([session.account().user().to_string()]),
            ))
            .await?;
        sources.push(MediaSource::Attachment(id));
    }
    Ok(sources)
}

fn path_of(source: &MediaSource) -> String {
    match source {
        MediaSource::Attachment(id) => format!("/attachments/{id}"),
        _ => unreachable!("attachments only"),
    }
}

#[test]
fn a_held_picture_answers_while_downloads_fill_every_slot() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let sources = attachments(&f, &session, 2800, 3).await?;
        let on_disk = sources[2].clone();
        session.media().fetch(on_disk.clone()).await?;
        let mut holds = Vec::new();
        let mut pending = Vec::new();
        for source in &sources[..2] {
            let mut hold = f.server().hold_next_rest("GET", &path_of(source)).await?;
            let media = session.media();
            let source = source.clone();
            pending.push(tokio::spawn(async move { media.fetch(source).await }));
            hold.wait_started().await?;
            holds.push(hold);
        }
        let answered =
            tokio::time::timeout(Duration::from_secs(5), session.media().fetch(on_disk)).await;
        assert!(
            answered.is_ok_and(|fetched| fetched.is_ok()),
            "a held picture never waits for a fetch slot"
        );
        drop(holds);
        for pending in pending {
            pending.await??;
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn requests_for_one_picture_share_one_download() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let source = attachments(&f, &session, 2810, 1).await?.remove(0);
        f.server().take_media_observations().await;
        let mut hold = f.server().hold_next_rest("GET", &path_of(&source)).await?;
        let mut pending = Vec::new();
        for _ in 0..3 {
            let media = session.media();
            let source = source.clone();
            pending.push(tokio::spawn(async move { media.fetch(source).await }));
        }
        // Whenever the other two ask, they join the flight or find its bytes on disk.
        hold.wait_started().await?;
        hold.release();
        for pending in pending {
            assert_eq!(pending.await??.value.bytes.len(), 8193);
        }
        assert_eq!(f.server().take_media_observations().await.len(), 1);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_download_a_denial_overtook_stores_nothing() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let whole = attachments(&f, &session, 2820, 1).await?.remove(0);
        let path = path_of(&whole);
        let mut hold = f.server().hold_next_rest("GET", &path).await?;
        let media = session.media();
        let request = whole.clone();
        let pending = tokio::spawn(async move { media.fetch(request).await });
        hold.wait_started().await?;
        let mut denied = encoded(path, BTreeSet::new());
        denied.status = 403;
        f.server().set_encoded_media(denied).await?;
        let range = MediaSource::Range {
            source: Box::new(whole.clone()),
            start_bytes: 2,
            end_bytes: 4,
        };
        assert!(session.media().fetch(range).await.is_err());
        hold.release();
        assert!(
            pending.await?.is_err(),
            "the request asks again after the denial, and is denied"
        );
        assert!(matches!(
            session.media().cached(whole).await,
            Err(MediaError::Unavailable)
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_download_no_request_waits_on_is_never_sent() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let sources = attachments(&f, &session, 2830, 4).await?;
        let mut holds = Vec::new();
        let mut busy = Vec::new();
        for source in &sources[..2] {
            let mut hold = f.server().hold_next_rest("GET", &path_of(source)).await?;
            let media = session.media();
            let source = source.clone();
            busy.push(tokio::spawn(async move { media.fetch(source).await }));
            hold.wait_started().await?;
            holds.push(hold);
        }
        // Waiting for a slot: one dropped alone, one dropped beside a request that stays.
        let gone = {
            let media = session.media();
            let source = sources[2].clone();
            tokio::spawn(async move { media.fetch(source).await })
        };
        let shared_gone = {
            let media = session.media();
            let source = sources[3].clone();
            tokio::spawn(async move { media.fetch(source).await })
        };
        let shared_kept = {
            let media = session.media();
            let source = sources[3].clone();
            tokio::spawn(async move { media.fetch(source).await })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        gone.abort();
        shared_gone.abort();
        // abort() schedules cancellation. Keep both slots occupied until the two
        // callers have actually dropped their fetch futures.
        assert!(matches!(gone.await, Err(error) if error.is_cancelled()));
        assert!(matches!(shared_gone.await, Err(error) if error.is_cancelled()));
        f.server().take_media_observations().await;
        drop(holds);
        for busy in busy {
            busy.await??;
        }
        assert_eq!(shared_kept.await??.value.bytes.len(), 8193);
        assert_eq!(
            f.server().take_media_observations().await.len(),
            1,
            "only the picture someone still waits for is downloaded"
        );
        assert!(matches!(
            session.media().cached(sources[2].clone()).await,
            Err(MediaError::Unavailable)
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
