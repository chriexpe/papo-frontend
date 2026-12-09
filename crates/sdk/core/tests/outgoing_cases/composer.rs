//! Atomic live-composer admission, autosave ordering and optimistic conflicts at the public SDK.

use super::*;

fn message(text: &str) -> OutgoingMessage {
    OutgoingMessage {
        content: text.into(),
        ..Default::default()
    }
}

fn authored_message(text: &str) -> OutgoingMessage {
    OutgoingMessage {
        embeds: vec![papo_sdk::EmbedInput {
            title: Some("ordered authoring input".into()),
            author: Some(papo_sdk::EmbedInputAuthor {
                name: Some(String::new()),
                url: None,
                icon_url: None,
            }),
            fields: Some(vec![
                papo_sdk::EmbedInputFieldsItem {
                    name: "first".into(),
                    value: "one".into(),
                    inline: Some(true),
                },
                papo_sdk::EmbedInputFieldsItem {
                    name: "second".into(),
                    value: String::new(),
                    inline: None,
                },
            ]),
            ..Default::default()
        }],
        ..message(text)
    }
}

fn draft(text: &str) -> DraftBody {
    DraftBody {
        message: message(text),
        ..Default::default()
    }
}

#[test]
fn an_admitted_send_and_its_draft_have_one_recovery_owner() -> Result {
    let mut f = Fixture::new(Config {
        rest: vec![RestStep {
            method: "POST".into(),
            path: "/messages".into(),
            delay_ms: 0,
            failure: Some(Failure {
                status: 500,
                slug: "internal".into(),
            }),
        }],
        ..Default::default()
    })?;
    let (account, channel) = f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let composer = queue.composer(channel);
        composer.save(1, draft("stored"), UnixMicros(1)).await?;
        composer
            .send(
                3,
                id(1),
                authored_message("live composition"),
                UnixMicros(3),
            )
            .await?;
        composer
            .save(2, draft("stale autosave"), UnixMicros(2))
            .await?;
        let cleared = composer.load().await?.ok_or("draft missing")?;
        assert_eq!(cleared.body.message.content, "");
        assert!(cleared.body.message.embeds.is_empty());
        assert_eq!(cleared.revision, 2);
        state(&session, id(1), OperationState::Unknown).await?;
        Ok::<_, Box<dyn std::error::Error>>((session.account(), channel))
    })??;
    f.reopen()?;
    f.run(async {
        let session = f.client().handle().session(account)?;
        let queue = session.outgoing();
        let composer = queue.composer(channel);
        let op = state(&session, id(1), OperationState::Unknown).await?;
        let OperationKind::Message(body) = op.kind.as_ref() else {
            return Err("wrong operation kind".into());
        };
        assert_eq!(body.content, "live composition");
        assert_eq!(
            serde_json::to_value(&body.embeds)?,
            serde_json::to_value(authored_message("live composition").embeds)?,
        );
        let restored = composer.load().await?.ok_or("no tombstone")?;
        assert_eq!(restored.body.message.content, "");
        assert!(restored.body.message.embeds.is_empty());
        assert_eq!(f.server().outgoing_request_counts().await.requests, 1);
        assert!(matches!(
            queue.retry(id(1), RetryDecision::DefiniteFailure).await,
            Err(OutgoingError::DuplicateRisk)
        ));
        composer.save(1, draft("next draft"), UnixMicros(4)).await?;
        queue
            .retry(id(1), RetryDecision::AcceptPossibleDuplicate)
            .await?;
        state(&session, id(1), OperationState::Sent).await?;
        assert_eq!(
            composer
                .load()
                .await?
                .ok_or("next draft missing")?
                .body
                .message
                .content,
            "next draft"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_late_send_preserves_newer_typing_and_a_rejected_send_never_consumes_a_revision() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, channel) = signed_in(&f).await?;
        let queue = session.outgoing();
        let composer = queue.composer(channel);
        assert!(composer.load().await?.is_none());
        composer
            .save(3, draft("newer typing"), UnixMicros(1))
            .await?;
        composer
            .send(2, id(2), message("earlier send"), UnixMicros(2))
            .await?;
        state(&session, id(2), OperationState::Sent).await?;
        assert_eq!(
            composer.load().await?.unwrap().body.message.content,
            "newer typing"
        );
        assert!(matches!(
            composer
                .send(5, id(2), message("duplicate"), UnixMicros(3))
                .await,
            Err(OutgoingError::AlreadyExists)
        ));
        composer
            .save(4, draft("earlier autosave can land"), UnixMicros(4))
            .await?;
        let other = queue.composer(channel);
        other.save(1, draft("other editor"), UnixMicros(5)).await?;
        assert!(matches!(
            composer
                .send(6, id(1), message("stale editor"), UnixMicros(6))
                .await,
            Err(OutgoingError::StaleDraft)
        ));
        let current = composer.load().await?.ok_or("other draft missing")?;
        assert_eq!(current.body.message.content, "other editor");
        assert_eq!(current.revision, 3);
        let snapshot = queue.subscribe().await?;
        assert!(!snapshot.borrow().operations.iter().any(|op| op.id == id(1)));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
