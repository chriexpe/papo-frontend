//! The media read policy over loopback: a representation this account holds answers from disk
//! while downloads hold every fetch slot, and a refresh takes its own admission, never a
//! picture's fetch slot, nor does a download wait behind a refresh.

use super::*;
use std::time::Duration;

/// Bytes that tell one attachment from another.
fn bytes_of(id: Uuid) -> Vec<u8> {
    let seed = u8::try_from(id.as_u128() % 251).unwrap_or_default();
    (0..4_000_u32)
        .map(|n| u8::try_from(n % 251).unwrap_or_default() ^ seed)
        .collect()
}

async fn serve(f: &Fixture, session: &Session, id: Uuid) -> Result {
    let mut entry = encoded(
        format!("/attachments/{id}"),
        BTreeSet::from([session.account().user().to_string()]),
    );
    entry.bytes = bytes_of(id);
    f.server().set_encoded_media(entry).await?;
    Ok(())
}

/// The next downloads of `ids`, held open by the server so they keep both fetch slots.
async fn hold_downloads(
    f: &Fixture,
    session: &Session,
    ids: [Uuid; 2],
) -> std::result::Result<Vec<impl Sized>, Box<dyn std::error::Error>> {
    let mut downloads = Vec::new();
    for id in ids {
        let mut download = f
            .server()
            .hold_next_rest("GET", &format!("/attachments/{id}"))
            .await?;
        let media = session.media();
        tokio::spawn(async move { media.fetch(MediaSource::Attachment(id), false).await });
        download.wait_started().await?;
        downloads.push(download);
    }
    Ok(downloads)
}

#[test]
fn a_held_picture_answers_while_downloads_hold_every_fetch_slot() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let [held, first, second] = [2901, 2902, 2903].map(Uuid::from_u128);
        for id in [held, first, second] {
            serve(&f, &session, id).await?;
        }
        session
            .media()
            .fetch(MediaSource::Attachment(held), false)
            .await?;
        let _downloads = hold_downloads(&f, &session, [first, second]).await?;
        let read = tokio::time::timeout(
            Duration::from_secs(5),
            session.media().fetch(MediaSource::Attachment(held), false),
        )
        .await
        .map_err(|_| "a held picture waited behind the downloads")??;
        assert_eq!(read.value.bytes.as_ref(), bytes_of(held).as_slice());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_refresh_takes_its_own_admission_not_a_fetch_slot() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let [shown, first, second] = [2904, 2905, 2906].map(Uuid::from_u128);
        for id in [shown, first, second] {
            serve(&f, &session, id).await?;
        }
        session
            .media()
            .fetch(MediaSource::Attachment(shown), false)
            .await?;
        let _downloads = hold_downloads(&f, &session, [first, second]).await?;
        let refreshed = tokio::time::timeout(
            Duration::from_secs(5),
            session.media().fetch(MediaSource::Attachment(shown), true),
        )
        .await
        .map_err(|_| "a refresh waited for a fetch slot")??;
        assert_eq!(refreshed.value.bytes.as_ref(), bytes_of(shown).as_slice());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_held_refresh_never_delays_a_download() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let [shown, wanted] = [2907, 2908].map(Uuid::from_u128);
        for id in [shown, wanted] {
            serve(&f, &session, id).await?;
        }
        session
            .media()
            .fetch(MediaSource::Attachment(shown), false)
            .await?;
        let mut refresh = f
            .server()
            .hold_next_rest("GET", &format!("/attachments/{shown}"))
            .await?;
        let media = session.media();
        tokio::spawn(async move { media.fetch(MediaSource::Attachment(shown), true).await });
        refresh.wait_started().await?;
        let downloaded = tokio::time::timeout(
            Duration::from_secs(5),
            session
                .media()
                .fetch(MediaSource::Attachment(wanted), false),
        )
        .await
        .map_err(|_| "a download waited behind a refresh")??;
        assert_eq!(downloaded.value.bytes.as_ref(), bytes_of(wanted).as_slice());
        refresh.release();
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
