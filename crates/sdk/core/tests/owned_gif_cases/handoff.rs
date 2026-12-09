//! A selection becomes durable only with the actual draft/outbox; confirmed use owns its recent.

use super::*;
use papo_sdk::{OutgoingError, RecentGif, RetryDecision};
use papo_test_server::{Failure, RestStep};

#[test]
fn unfavorited_draft_and_unknown_operation_survive_restart_and_only_sent_records_recent() -> Result
{
    let mut f = Fixture::new(Config {
        rest: vec![RestStep {
            method: "POST".into(),
            path: "/messages".into(),
            delay_ms: 0,
            failure: Some(Failure {
                status: 503,
                slug: "internal".into(),
            }),
        }],
        ..Config::default()
    })?;
    let (account, channel, owned) = f.run(async {
        let (session, _, channel) = accounts(&f).await?;
        let owned = acquire(&f, &session, 31, false).await?;
        let selected = session.expressions().select_owned_gif(owned.id).await?;
        assert_eq!(
            session.expressions().snapshot().await?.recents,
            [] as [papo_sdk::RecentGif; 0]
        );
        let revision = session
            .outgoing()
            .save_draft(channel, body(selected), UnixMicros(1), Some(0))
            .await?;
        session
            .expressions()
            .favorite_owned_gif(owned.id, false)
            .await?;
        session.media().clear_cache().await?;
        session
            .outgoing()
            .enqueue_draft(channel, id(200), revision, UnixMicros(2))
            .await?;
        state(&session, id(200), OperationState::Unknown).await?;
        assert_eq!(
            session.expressions().snapshot().await?.recents,
            [] as [papo_sdk::RecentGif; 0]
        );
        assert_eq!(read(&session, &owned).await?, gif(31));
        Ok::<_, Box<dyn std::error::Error>>((session.account(), channel, owned))
    })??;
    f.reopen()?;
    f.run(async {
        let session = f.client().handle().wait_for_session(account).await?;
        fixture::online(&session).await?;
        let queue = session.outgoing();
        state(&session, id(200), OperationState::Unknown).await?;
        assert_eq!(
            session.expressions().snapshot().await?.recents,
            [] as [papo_sdk::RecentGif; 0]
        );
        assert_eq!(
            session.expressions().snapshot().await?.favorite_owned_gifs,
            [] as [papo_sdk::OwnedGif; 0]
        );
        let restored = queue.draft(channel).await?.unwrap();
        assert_eq!(restored.body.message.attachments.len(), 1);
        assert_eq!(read(&session, &owned).await?, gif(31));
        assert!(matches!(
            queue.retry(id(200), RetryDecision::DefiniteFailure).await,
            Err(OutgoingError::DuplicateRisk)
        ));
        queue
            .retry(id(200), RetryDecision::AcceptPossibleDuplicate)
            .await?;
        state(&session, id(200), OperationState::Sent).await?;
        drop(restored);
        // Waiting through the queue's existing serial guard also observes post-Sent collection.
        let draft = queue.draft(channel).await?.unwrap();
        assert!(draft.body.message.attachments.is_empty());
        queue.discard(id(200)).await?;
        session.media().clear_cache().await?;
        assert_eq!(
            session.expressions().snapshot().await?.recents,
            [RecentGif::Owned(owned.clone())]
        );
        assert_eq!(
            read(&session, &owned).await?,
            gif(31),
            "confirmed recent independently retains bytes"
        );
        assert_eq!(f.server().outgoing_request_counts().await.requests, 2);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn captured_old_draft_keeps_its_source_but_serialized_unknown_or_foreign_markers_cannot() -> Result
{
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, other, channel) = accounts(&f).await?;
        let owned = acquire(&f, &session, 32, false).await?;
        let selected = session.expressions().select_owned_gif(owned.id).await?;
        // A live staged selection is never serialized; take the marker the SDK itself persisted.
        let revision = session
            .outgoing()
            .save_draft(channel, body(selected), UnixMicros(1), None)
            .await?;
        let stored: Vec<u8> = rusqlite::Connection::open(f.profile.path().join("state.sqlite"))?
            .query_row(
                "SELECT body FROM drafts WHERE user_id = ?1",
                [session.account().user().as_bytes()],
                |row| row.get(0),
            )?;
        let marker =
            serde_json::from_slice::<serde_json::Value>(&stored)?["message"]["attachments"][0]
                ["owned_gif"]
                .clone();
        assert!(
            marker.is_object(),
            "the persisted draft keeps its owned GIF marker"
        );
        let untrusted = |marker: serde_json::Value| -> Result<OutgoingAttachment> {
            let mut value =
                serde_json::to_value(OutgoingAttachment::from_bytes("untrusted.gif", gif(32)))?;
            value["owned_gif"] = marker;
            Ok(serde_json::from_value(value)?)
        };
        assert!(matches!(
            other
                .outgoing()
                .save_draft(
                    channel,
                    body(untrusted(marker.clone())?),
                    UnixMicros(0),
                    None
                )
                .await,
            Err(OutgoingError::NotFound)
        ));
        let mut forged = marker.clone();
        forged["gif"]["id"] = serde_json::json!(id(9_999));
        assert!(matches!(
            session
                .outgoing()
                .save_draft(channel, body(untrusted(forged)?), UnixMicros(0), None)
                .await,
            Err(OutgoingError::NotFound)
        ));
        let captured = session.outgoing().draft(channel).await?.unwrap();
        session
            .expressions()
            .favorite_owned_gif(owned.id, false)
            .await?;
        session
            .outgoing()
            .save_draft(channel, DraftBody::default(), UnixMicros(2), Some(revision))
            .await?;
        assert!(
            session
                .media()
                .fetch(MediaSource::OwnedGif(owned.id))
                .await
                .is_err(),
            "a temporary source pin is not durable lookup authority"
        );
        assert!(matches!(
            session
                .outgoing()
                .save_draft(channel, body(untrusted(marker)?), UnixMicros(3), None)
                .await,
            Err(OutgoingError::NotFound)
        ));
        session.media().clear_cache().await?;
        // A new acquisition gets a new identity once the old identity has no durable owner.
        // It shares the CAS file, but cannot invalidate the still-live old composition.
        let replacement = acquire(&f, &session, 32, false).await?;
        assert_ne!(replacement.id, owned.id);
        session
            .outgoing()
            .enqueue(
                channel,
                id(201),
                OperationKind::Message(captured.body.message),
                UnixMicros(4),
            )
            .await?;
        state(&session, id(201), OperationState::Sent).await?;
        assert_eq!(
            session.expressions().snapshot().await?.recents,
            [RecentGif::Owned(owned.clone())]
        );
        assert_eq!(
            session.expressions().snapshot().await?.favorite_owned_gifs,
            [replacement]
        );
        assert_eq!(read(&session, &owned).await?, gif(32));
        assert_eq!(f.server().outgoing_request_counts().await.requests, 1);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn removed_session_capture_cannot_restore_owned_identity_into_same_user_replacement() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, _, channel) = accounts(&f).await?;
        let owned = acquire(&f, &session, 33, false).await?;
        let selected = session.expressions().select_owned_gif(owned.id).await?;
        let account = session.account();
        let client = f.client().handle();
        client.remove_account(account).await?;
        assert!(session.is_closed());

        let auth = client.auth(account.server())?;
        let replacement = login(&auth, "gifowner").await?;
        fixture::online(&replacement).await?;
        assert_eq!(replacement.account(), account);
        assert_eq!(
            replacement
                .expressions()
                .snapshot()
                .await?
                .favorite_owned_gifs,
            [] as [papo_sdk::OwnedGif; 0]
        );

        // Recreate the exact staged blob in the replacement account. Refusal must come
        // from the old capture's revoked incarnation, never from coincidentally missing bytes.
        let current = acquire(&f, &replacement, 33, false).await?;
        let fresh = replacement
            .expressions()
            .select_owned_gif(current.id)
            .await?;
        assert_ne!(current.id, owned.id);
        assert_eq!(selected.staged(), fresh.staged());
        assert!(matches!(
            replacement
                .outgoing()
                .save_draft(channel, body(selected.clone()), UnixMicros(1), None)
                .await,
            Err(OutgoingError::Session(papo_sdk::ClientError::Closed))
        ));
        assert!(matches!(
            replacement
                .outgoing()
                .enqueue(
                    channel,
                    id(202),
                    OperationKind::Message(message(selected)),
                    UnixMicros(2)
                )
                .await,
            Err(OutgoingError::Session(papo_sdk::ClientError::Closed))
        ));
        assert!(replacement.outgoing().draft(channel).await?.is_none());
        assert!(
            replacement
                .media()
                .fetch(MediaSource::OwnedGif(owned.id))
                .await
                .is_err()
        );
        assert_eq!(
            replacement.expressions().snapshot().await?.recents,
            [] as [papo_sdk::RecentGif; 0]
        );
        assert_eq!(f.server().outgoing_request_counts().await.requests, 0);

        replacement
            .outgoing()
            .save_draft(channel, body(fresh), UnixMicros(3), None)
            .await?;
        replacement
            .expressions()
            .favorite_owned_gif(current.id, false)
            .await?;
        assert_eq!(
            read(&replacement, &current).await?,
            gif(33),
            "the replacement's own captured draft retains its source"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
