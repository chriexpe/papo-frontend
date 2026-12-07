//! Reading a video by ranges: one request for sequential reading, the file kept once every byte
//! is in, a held file read in place, a server that ignores ranges read once, seeks asking only
//! for what is not written, pictures not held behind it, and nothing kept that an invalidation
//! overtook.

use super::*;

/// A video of `length` bytes whose every byte tells its offset.
fn video(length: usize) -> Vec<u8> {
    (0..length)
        .map(|at| u8::try_from(at % 251).unwrap_or(0))
        .collect()
}

/// Serves `bytes` at attachment `id` for `session`, answering ranges when `ranges`.
async fn serve(f: &Fixture, session: &Session, id: Uuid, bytes: Vec<u8>, ranges: bool) -> Result {
    let mut answer = encoded(
        format!("/attachments/{id}"),
        BTreeSet::from([session.account().user().to_string()]),
    );
    answer.bytes = bytes;
    answer.ranges = ranges;
    f.server().set_encoded_media(answer).await?;
    Ok(())
}

/// Reads all of `stream` front to back in `piece`-byte reads.
async fn read_all(stream: &papo_sdk::MediaStream, piece: usize) -> Result<Vec<u8>> {
    let mut read = Vec::new();
    loop {
        let bytes = stream.read(read.len() as u64, piece).await?;
        if bytes.is_empty() {
            return Ok(read);
        }
        read.extend_from_slice(&bytes);
    }
}

/// `source` as this account holds it, once the stream that read it through has stored it.
async fn kept(session: &Session, source: &MediaSource) -> Result<Vec<u8>> {
    for _ in 0..200 {
        if let Ok(held) = session.media().cached(source.clone()).await {
            return Ok(held.value.bytes.to_vec());
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    Err("never kept".into())
}

fn partial_files(f: &Fixture) -> Result<usize> {
    let mut found = 0;
    for prefix in std::fs::read_dir(f.profile.path().join("media"))? {
        let prefix = prefix?;
        if prefix.file_type()?.is_dir() {
            for file in std::fs::read_dir(prefix.path())? {
                if file?.path().extension().is_some_and(|ext| ext == "partial") {
                    found += 1;
                }
            }
        }
    }
    Ok(found)
}

#[test]
fn a_video_read_through_is_one_request_and_is_kept_then_read_in_place() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let id = Uuid::from_u128(2900);
        let bytes = video(3 * 1024 * 1024 + 17);
        serve(&f, &session, id, bytes.clone(), true).await?;
        f.server().take_media_observations().await;
        let source = MediaSource::Attachment(id);
        let stream = session.media().stream(source.clone()).await?.value;
        assert_eq!(stream.total_bytes(), Some(bytes.len() as u64));
        assert_eq!(read_all(&stream, 256 * 1024).await?, bytes);
        let asked = f.server().take_media_observations().await;
        assert_eq!(asked.len(), 1, "one request for reading front to back");
        assert_eq!(asked[0].range.as_deref(), Some("bytes=0-"));
        drop(stream);
        assert_eq!(
            kept(&session, &source).await?,
            bytes,
            "every byte read: kept whole"
        );
        let held = session.media().stream(source).await?.value;
        assert_eq!(read_all(&held, 1024 * 1024).await?, bytes);
        assert!(
            f.server().take_media_observations().await.is_empty(),
            "a held video is read in place"
        );
        assert_eq!(partial_files(&f)?, 0);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_server_that_ignores_ranges_is_read_once_whatever_is_read_first() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let id = Uuid::from_u128(2901);
        let bytes = video(2 * 1024 * 1024);
        serve(&f, &session, id, bytes.clone(), false).await?;
        f.server().take_media_observations().await;
        let source = MediaSource::Attachment(id);
        let stream = session.media().stream(source.clone()).await?.value;
        // A demuxer looking for its index at the end first.
        let tail = stream.read(bytes.len() as u64 - 100, 100).await?;
        assert_eq!(tail, bytes[bytes.len() - 100..]);
        assert_eq!(read_all(&stream, 128 * 1024).await?, bytes);
        assert_eq!(
            f.server().take_media_observations().await.len(),
            1,
            "the whole answer is read once, never asked for again"
        );
        drop(stream);
        assert_eq!(kept(&session, &source).await?, bytes);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_seek_asks_from_there_once_and_written_bytes_are_not_asked_again() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let id = Uuid::from_u128(2902);
        // Past the read-ahead, so the first request pauses before the end.
        let length = 20 * 1024 * 1024;
        let bytes = video(length);
        serve(&f, &session, id, bytes.clone(), true).await?;
        f.server().take_media_observations().await;
        let stream = session
            .media()
            .stream(MediaSource::Attachment(id))
            .await?
            .value;
        assert_eq!(stream.read(0, 1024).await?, bytes[..1024]);
        let far = (length - 1024 * 1024) as u64;
        assert_eq!(
            stream.read(far, 1024).await?,
            bytes[length - 1024 * 1024..length - 1024 * 1024 + 1024]
        );
        // Back to where playback was, then through the end.
        assert_eq!(read_all(&stream, 1024 * 1024).await?, bytes);
        let asked: Vec<_> = f
            .server()
            .take_media_observations()
            .await
            .into_iter()
            .filter_map(|asked| asked.range)
            .collect();
        assert_eq!(asked[0], "bytes=0-");
        assert_eq!(asked[1], format!("bytes={far}-"));
        // Then the part between, from where playback went back to, and, when the request at
        // the seek was left before the end, the rest past what it wrote, each from a new start.
        assert!(asked.len() <= 4, "{asked:?}");
        let mut starts = asked.clone();
        starts.sort();
        starts.dedup();
        assert_eq!(starts.len(), asked.len(), "no start asked twice: {asked:?}");
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn pictures_are_not_held_behind_a_video_streaming() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let video_id = Uuid::from_u128(2903);
        serve(&f, &session, video_id, video(24 * 1024 * 1024), true).await?;
        let stream = session
            .media()
            .stream(MediaSource::Attachment(video_id))
            .await?
            .value;
        stream.read(0, 1024).await?;
        for n in [2904u128, 2905, 2906] {
            let id = Uuid::from_u128(n);
            serve(&f, &session, id, video(4096), false).await?;
            let picture = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                session.media().fetch(MediaSource::Attachment(id)),
            )
            .await;
            assert!(
                picture.is_ok_and(|fetched| fetched.is_ok()),
                "a picture downloads while the video streams"
            );
        }
        drop(stream);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_stream_left_before_its_end_keeps_nothing() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let id = Uuid::from_u128(2907);
        serve(&f, &session, id, video(12 * 1024 * 1024), true).await?;
        let source = MediaSource::Attachment(id);
        let stream = session.media().stream(source.clone()).await?.value;
        stream.read(0, 64 * 1024).await?;
        drop(stream);
        // The download stops with its stream; its partial file goes with it.
        let mut left = partial_files(&f)?;
        for _ in 0..100 {
            if left == 0 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            left = partial_files(&f)?;
        }
        assert_eq!(left, 0);
        assert!(matches!(
            session.media().cached(source).await,
            Err(MediaError::Unavailable)
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_held_video_that_no_longer_matches_is_downloaded_again() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let id = Uuid::from_u128(2908);
        let bytes = video(1024 * 1024);
        serve(&f, &session, id, bytes.clone(), true).await?;
        let source = MediaSource::Attachment(id);
        session.media().fetch(source.clone()).await?;
        for prefix in std::fs::read_dir(f.profile.path().join("media"))? {
            let prefix = prefix?;
            if prefix.file_type()?.is_dir() {
                for file in std::fs::read_dir(prefix.path())? {
                    std::fs::write(file?.path(), vec![0; bytes.len()])?;
                }
            }
        }
        f.server().take_media_observations().await;
        let stream = session.media().stream(source).await?.value;
        assert_eq!(read_all(&stream, 256 * 1024).await?, bytes);
        assert_eq!(
            f.server().take_media_observations().await.len(),
            1,
            "the damaged file was caught before its first byte was read"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_stream_a_denial_overtook_keeps_nothing() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _) = accounts(&f).await?;
        let id = Uuid::from_u128(2909);
        let bytes = video(12 * 1024 * 1024);
        serve(&f, &session, id, bytes.clone(), true).await?;
        let source = MediaSource::Attachment(id);
        let stream = session.media().stream(source.clone()).await?.value;
        stream.read(0, 1024).await?;
        // A thumbnail fetch sees the denial and revokes the attachment's family.
        let mut denied = encoded(format!("/attachments/{id}/thumbnail"), BTreeSet::new());
        denied.status = 403;
        f.server().set_encoded_media(denied).await?;
        assert!(
            session
                .media()
                .fetch(MediaSource::Thumbnail(id))
                .await
                .is_err()
        );
        // The stream still reads what it was allowed to start, but keeps none of it.
        assert_eq!(read_all(&stream, 1024 * 1024).await?, bytes);
        drop(stream);
        assert!(matches!(
            session.media().cached(source).await,
            Err(MediaError::Unavailable)
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn signing_out_does_not_wait_on_a_stream_its_reader_paused() -> Result {
    let mut f = Fixture::new(Config::default())?;
    let (stream, prefix, removed, source) = f.run(async {
        let (session, _) = accounts(&f).await?;
        let id = Uuid::from_u128(2907);
        // Past the read-ahead, so the download pauses for the reader.
        serve(&f, &session, id, video(20 * 1024 * 1024), true).await?;
        let stream = session
            .media()
            .stream(MediaSource::Attachment(id))
            .await?
            .value;
        let prefix = stream.read(0, 1024).await?;
        // The stream stays open, its reader paused, while the account signs out.
        f.client()
            .handle()
            .remove_account(session.account())
            .await?;
        assert!(
            stream.read(19 * 1024 * 1024, 1024).await.is_err(),
            "a read waiting on the stopped download ends"
        );
        Ok::<_, Box<dyn std::error::Error>>((
            stream,
            prefix,
            session.account(),
            MediaSource::Attachment(id),
        ))
    })??;
    // The transfer keeps its partial until its reader is dropped. Holding the reader
    // does not keep the removed account or the now closed client's profile lock.
    f.close_client()?;
    f.reopen()?;
    f.run(async {
        assert!(f.client().handle().session(removed).is_err());
        f.server().take_media_observations().await;
        assert_eq!(stream.read(0, prefix.len()).await?, prefix);
        assert!(stream.read(19 * 1024 * 1024, 1024).await.is_err());
        assert!(f.server().take_media_observations().await.is_empty());
        let handle = f.client().handle();
        let accounts = handle.subscribe_registry().borrow().accounts.clone();
        let other = accounts.first().ok_or("missing remaining account")?;
        assert!(
            handle
                .session(other.id)?
                .media()
                .cached(source)
                .await
                .is_err()
        );
        drop(stream);
        assert_eq!(partial_files(&f)?, 0);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
