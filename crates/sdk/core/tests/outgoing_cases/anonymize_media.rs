//! Anonymizing audio and video over loopback (Stage 2): what the server receives is the cleaned
//! file under a random name, its media unchanged; a recognised container the SDK cannot clean is
//! refused whether anonymizing is required or only "where supported"; and a file sent while it
//! still copies is cleaned the same way once it is ready.

use super::*;
use papo_sdk::{Anonymize, AttachmentEdit, AvError, UnsupportedMedia};
use sha2::{Digest, Sha256};

const SECRET: &[u8] = b"GPS-SECRET-48.8584N";

/// An Ogg Opus file made by `FFmpeg` from the voice recorder's own pipeline, tagged with the
/// secret as title, artist and location.
fn recording() -> Vec<u8> {
    fixture("opus-tagged.ogg")
}

fn fixture(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/av_containers/testdata")
        .join(name);
    std::fs::read(path).unwrap()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn edit(anonymize: Anonymize) -> AttachmentEdit {
    AttachmentEdit {
        anonymize,
        ..AttachmentEdit::default()
    }
}

fn message_with(attachment: OutgoingAttachment) -> OperationKind {
    OperationKind::Message(OutgoingMessage {
        attachments: vec![attachment],
        ..Default::default()
    })
}

#[test]
fn an_anonymized_recording_reaches_the_server_clean_under_a_random_name() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let original = recording();
        assert!(contains(&original, SECRET) && contains(&original, b"Lavf"));
        session
            .outgoing()
            .enqueue(
                channel,
                id(1),
                message_with(
                    OutgoingAttachment::from_bytes("audio_20261203_141502.ogg", original.clone())
                        .with_edit(edit(Anonymize::WhereSupported)),
                ),
                UnixMicros(0),
            )
            .await?;
        state(&session, id(1), OperationState::Sent).await?;
        let upload = f.server().take_received_upload().await.ok_or("no upload")?;
        let (stem, extension) = upload.files[0]
            .filename
            .split_once('.')
            .ok_or("no extension")?;
        assert_eq!((stem.len(), extension), (papo_sdk::NAME_LENGTH, "ogg"));
        let body = f.server().take_message_body().await.ok_or("no body")?;
        assert!(!contains(&body, SECRET) && !contains(&body, b"Lavf"));
        assert!(contains(&body, b"OpusTags\0\0\0\0\0\0\0\0"));
        // The audio packets are the original's: its last page's body is in the upload.
        let last_page = original
            .windows(4)
            .rposition(|window| window == b"OggS")
            .ok_or("no page")?;
        let segments = usize::from(original[last_page + 26]);
        let body_start = last_page + 27 + segments;
        assert!(contains(&body, &original[body_start..]));
        assert_ne!(
            upload.files[0].sha256,
            <[u8; 32]>::from(Sha256::digest(&original))
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_recognised_container_without_a_cleaner_is_refused_even_where_supported() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let aiff = [b"FORM\0\0\0\x2eAIFFCOMM".as_slice(), SECRET, &[0; 16]].concat();
        for (local, anonymize) in [(1, Anonymize::WhereSupported), (2, Anonymize::Required)] {
            let refused = queue
                .enqueue(
                    channel,
                    id(local),
                    message_with(
                        OutgoingAttachment::from_bytes("memo.aiff", aiff.clone())
                            .with_edit(edit(anonymize)),
                    ),
                    UnixMicros(0),
                )
                .await;
            assert!(matches!(
                refused,
                Err(OutgoingError::Media(AvError::Unsupported(
                    UnsupportedMedia::Container
                )))
            ));
        }
        let damaged = [b"OggS\0\x02".as_slice(), &[0; 40]].concat();
        let refused = queue
            .enqueue(
                channel,
                id(3),
                message_with(
                    OutgoingAttachment::from_bytes("broken.ogg", damaged)
                        .with_edit(edit(Anonymize::WhereSupported)),
                ),
                UnixMicros(0),
            )
            .await;
        assert!(matches!(
            refused,
            Err(OutgoingError::Media(AvError::Malformed))
        ));
        assert!(queue.subscribe().await?.borrow().operations.is_empty());
        assert!(f.server().take_received_upload().await.is_none());
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_staged_recording_inspects_as_cleanable_audio() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let staged = queue
            .stage_attachment(std::io::Cursor::new(recording()))
            .await?;
        let inspected = queue.inspect_attachment(&staged).await?;
        assert!(matches!(
            inspected,
            papo_sdk::AttachmentInspection::Media(info)
                if info.container == papo_sdk::MediaContainer::Ogg
        ));
        let document = queue
            .stage_attachment(std::io::Cursor::new(b"%PDF-1.7".to_vec()))
            .await?;
        assert_eq!(
            queue.inspect_attachment(&document).await?,
            papo_sdk::AttachmentInspection::Other
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn with_anonymize_off_a_recording_goes_byte_for_byte() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let original = recording();
        session
            .outgoing()
            .enqueue(
                channel,
                id(1),
                message_with(OutgoingAttachment::from_bytes("memo.ogg", original.clone())),
                UnixMicros(0),
            )
            .await?;
        state(&session, id(1), OperationState::Sent).await?;
        let upload = f.server().take_received_upload().await.ok_or("no upload")?;
        assert_eq!(upload.files[0].filename, "memo.ogg");
        assert_eq!(
            upload.files[0].sha256,
            <[u8; 32]>::from(Sha256::digest(&original))
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_recording_sent_while_still_copying_is_cleaned_once_ready() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let original = recording();
        // A pending copy puts the message on the Preparing path, which applies edits off the
        // queue's serial lock once the file is ready.
        let pending = queue.begin_staging(std::io::Cursor::new(original.clone()))?;
        let attachment = OutgoingAttachment::from_pending("memo.ogg", pending)
            .with_edit(edit(Anonymize::WhereSupported));
        queue
            .enqueue(channel, id(1), message_with(attachment), UnixMicros(0))
            .await?;
        state(&session, id(1), OperationState::Sent).await?;
        let upload = f.server().take_received_upload().await.ok_or("no upload")?;
        assert_ne!(upload.files[0].filename, "memo.ogg");
        let body = f.server().take_message_body().await.ok_or("no body")?;
        assert!(!contains(&body, SECRET));
        assert!(contains(&body, b"OpusTags\0\0\0\0\0\0\0\0"));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn anonymized_videos_reach_the_server_neutralized_in_place() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        for (local, name) in [(1, "tagged.mp4"), (2, "tagged.webm"), (3, "tagged.m4a")] {
            let original = fixture(name);
            session
                .outgoing()
                .enqueue(
                    channel,
                    id(local),
                    message_with(
                        OutgoingAttachment::from_bytes(name, original.clone())
                            .with_edit(edit(Anonymize::WhereSupported)),
                    ),
                    UnixMicros(0),
                )
                .await?;
            state(&session, id(local), OperationState::Sent).await?;
            let upload = f.server().take_received_upload().await.ok_or("no upload")?;
            let extension = name.rsplit_once('.').map(|(_, extension)| extension);
            assert_eq!(
                upload.files[0]
                    .filename
                    .rsplit_once('.')
                    .map(|(_, extension)| extension),
                extension
            );
            assert_ne!(upload.files[0].filename, name);
            let body = f.server().take_message_body().await.ok_or("no body")?;
            assert!(
                !contains(&body, SECRET) && !contains(&body, b"Lavf"),
                "{name}"
            );
            // In place: only a trailer may go.
            assert!(upload.files[0].size_bytes <= original.len() as u64);
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_fragmented_mp4_is_refused_even_where_supported() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let fragmented = [b"\0\0\0\x10ftypiso6\0\0\0\0".as_slice(), b"\0\0\0\x08moof"].concat();
        let refused = session
            .outgoing()
            .enqueue(
                channel,
                id(1),
                message_with(
                    OutgoingAttachment::from_bytes("clip.mp4", fragmented)
                        .with_edit(edit(Anonymize::WhereSupported)),
                ),
                UnixMicros(0),
            )
            .await;
        assert!(matches!(
            refused,
            Err(OutgoingError::Media(AvError::Unsupported(
                UnsupportedMedia::Fragmented
            )))
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
