//! Spoiler attachments over loopback: the server receives the spoilers' multipart indices in
//! `spoiler_attachments`, and nothing for a message without one.

use super::*;

#[test]
fn a_spoiler_reaches_the_server_by_its_multipart_index() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let message = |spoiler: bool| {
            OperationKind::Message(OutgoingMessage {
                attachments: vec![
                    OutgoingAttachment::from_bytes("plain.txt", b"seen".to_vec()),
                    OutgoingAttachment::from_bytes("ending.txt", b"hidden".to_vec())
                        .with_spoiler(spoiler),
                ],
                ..Default::default()
            })
        };
        let outgoing = session.outgoing();
        outgoing
            .enqueue(channel, id(1), message(true), UnixMicros(0))
            .await?;
        state(&session, id(1), OperationState::Sent).await?;
        let upload = f.server().take_received_upload().await.ok_or("no upload")?;
        assert_eq!(
            upload.fields.get("spoiler_attachments").map(String::as_str),
            Some("[1]")
        );
        assert_eq!(upload.files[1].filename, "ending.txt", "its name is kept");
        outgoing
            .enqueue(channel, id(2), message(false), UnixMicros(1))
            .await?;
        state(&session, id(2), OperationState::Sent).await?;
        let upload = f.server().take_received_upload().await.ok_or("no upload")?;
        assert!(!upload.fields.contains_key("spoiler_attachments"));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
