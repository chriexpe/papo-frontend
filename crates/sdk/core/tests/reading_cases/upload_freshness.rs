//! Same-incarnation upload readback races over HTTP, the reading writer and its SQLite projection.

use super::{CHANNEL, Fixture, Result, channel, config, fixture, history, report, signed_in};
use papo_api::wire::Message;
use papo_sdk::{AccountId, MessageKey, Session, UnreadCount, Uuid, operations::MetadataScope};
use papo_test_server::{RestHold, TestServer};
use rusqlite::Connection;
use serde_json::Value;

const P: u128 = 100;
const A: u128 = 200;
const B: u128 = 400;
const MENTION: u128 = 500;
const B_ACK: &str = "2026-03-02T00:00:00Z";

#[derive(Clone, Copy)]
enum NewMark {
    Pending,
    Resolved,
    ResolvedDuringLookup,
}

fn message(id: u128, micros: u32, content: String) -> Message {
    Message {
        id: Some(Uuid::from_u128(id).to_string()),
        channel_id: Some(CHANNEL.into()),
        author_id: Some("20000000-0000-4000-8000-000000000001".into()),
        created_at: Some(format!("2026-01-01T00:00:00.{micros:06}Z")),
        content: Some(content),
        ..Message::default()
    }
}

fn stored(db: &Connection) -> Result<Value> {
    let blob: Vec<u8> = db.query_row(
        "SELECT uploaded_point FROM read_points WHERE channel_id=?1",
        [channel().as_bytes().as_slice()],
        |row| row.get(0),
    )?;
    Ok(serde_json::from_slice(&blob)?)
}

async fn badge(session: &Session, expected: Option<bool>, mentions: UnreadCount) -> Result {
    let mut badges = session.subscribe_badges();
    badges
        .wait_for(|image| {
            image.channels.get(&channel()).is_some_and(|badge| {
                badge.has_unread == expected && badge.mention_count == mentions
            })
        })
        .await?;
    Ok(())
}

async fn settled(db: &Connection) -> Result<Value> {
    // A read image version alone can be advanced by unrelated history maintenance.
    // The trigger witnesses the actual FULL upload settlement, even if its known key was already B.
    loop {
        let bytes: Option<Vec<u8>> = db.query_row(
            "SELECT (SELECT mark FROM settled_reads LIMIT 1)",
            [],
            |row| row.get(0),
        )?;
        if let Some(blob) = bytes {
            return Ok(serde_json::from_slice(&blob)?);
        }
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    }
}

async fn hold_old_readback(
    server: &TestServer,
    session: &Session,
    kind: NewMark,
) -> Result<RestHold> {
    let pending = matches!(kind, NewMark::Pending);
    let mut first = vec![
        message(P, 1, "local point".into()),
        message(
            MENTION,
            500,
            format!("@mention(<@{}>)", session.account().user()),
        ),
    ];
    if !pending {
        first.push(message(B, 400, "new mark".into()));
    }
    server.seed_messages(CHANNEL, first).await?;
    let snapshot = history(session).await?;
    let put_path = format!("/channels/{CHANNEL}/read");
    let mut put = server.hold_next_rest("PUT", &put_path).await?;
    let mut old = server.hold_next_rest("GET", "/channels").await?;
    report(session, &snapshot, 0).await?;
    put.wait_started().await?;

    // A is beyond the newest-page resolver's 100-row horizon. B is in that page,
    // and only the resolved variant had B in local history before the refresh.
    let mut unseen = vec![message(A, 2, "old mark".into())];
    unseen.extend((0..100_u32).map(|i| message(1000 + u128::from(i), 3 + i, "gap".into())));
    if pending {
        unseen.push(message(B, 400, "new mark".into()));
    }
    server.seed_messages(CHANNEL, unseen).await?;
    let user = session.account().user().to_string();
    server
        .set_read_mark(
            &user,
            CHANNEL,
            &Uuid::from_u128(A).to_string(),
            "2026-03-01T00:00:00Z",
        )
        .await?;
    put.release();
    old.wait_started().await?;
    let path = format!("/channels/{CHANNEL}/messages");
    // In this schedule the metadata GET was still current when it returned. The
    // awaited newest-page lookup is the part overtaken by the newer observation.
    if matches!(kind, NewMark::ResolvedDuringLookup) {
        let mut lookup = server.hold_next_rest("GET", &path).await?;
        old.release();
        lookup.wait_started().await?;
        old = lookup;
    }
    Ok(old)
}

async fn race(f: &Fixture, kind: NewMark) -> Result<AccountId> {
    let session = signed_in(f).await?;
    let pending = matches!(kind, NewMark::Pending);
    let generation = session.generation();
    fixture::caught_up(&session, generation).await?;
    let server = f.server();
    let original_history = session.history(channel()).await?;
    let old = hold_old_readback(server, &session, kind).await?;
    let user = session.account().user().to_string();
    let path = format!("/channels/{CHANNEL}/messages");
    server
        .set_read_mark(&user, CHANNEL, &Uuid::from_u128(B).to_string(), B_ACK)
        .await?;
    let mut resolving = if pending {
        Some(server.hold_next_rest("GET", &path).await?)
    } else {
        None
    };
    session
        .operations()
        .refresh_metadata(MetadataScope::Channels)
        .await?;
    if let Some(page) = &mut resolving {
        page.wait_started().await?;
    }
    let db = Connection::open(f.profile.path().join("state.sqlite"))?;
    let before = stored(&db)?;
    assert_eq!(before["message_id"], Uuid::from_u128(B).to_string());
    assert_eq!(before["created_at_us"].is_null(), pending);
    if pending {
        badge(&session, None, UnreadCount::AtLeast(0)).await?;
    } else {
        badge(&session, Some(true), UnreadCount::Exact(1)).await?;
    }

    let mut changes = session.subscribe_reading();
    db.execute_batch(
        "CREATE TABLE settled_reads(mark BLOB);
        CREATE TRIGGER watch_upload AFTER UPDATE OF uploaded_point ON read_points
        BEGIN INSERT INTO settled_reads VALUES(NEW.uploaded_point); END;",
    )?;
    old.release();
    let confirmed = settled(&db).await?;
    assert_eq!(
        confirmed["message_id"],
        Uuid::from_u128(B).to_string(),
        "stale readback overwrote the newer server mark"
    );
    assert_eq!(confirmed["recorded_at"], B_ACK);
    // An empty visibility report queues behind the writer observed by the SQL trigger.
    // Its return establishes that the reading image was published without advancing another point.
    session
        .reading_observer()
        .report_visible(
            channel(),
            generation,
            original_history.subscribe().await?.snapshot.version,
            &[],
            papo_sdk::VisibilityContinuity::Continuous,
        )
        .await?;
    if let Some(page) = resolving {
        let waiting = super::reading(&mut changes, |s| {
            s.uploaded_point
                .is_some_and(|k| k.message_id == Uuid::from_u128(P))
        })
        .await?;
        assert_eq!(waiting.unread_count, UnreadCount::AtLeast(0));
        badge(&session, None, UnreadCount::AtLeast(0)).await?;
        assert!(confirmed["created_at_us"].is_null());
        page.release();
    }
    let newer = super::reading(&mut changes, |s| {
        s.uploaded_point
            .is_some_and(|k| k.message_id == Uuid::from_u128(B))
            && s.unread_count == UnreadCount::Exact(1)
    })
    .await?;
    assert_eq!(
        newer.local_point.map(|k| k.message_id),
        Some(Uuid::from_u128(P))
    );
    assert_eq!(newer.first_unread, Some(Uuid::from_u128(MENTION)));
    badge(&session, Some(true), UnreadCount::Exact(1)).await?;
    // The original capability would be sealed if a revoke/regrant had changed the incarnation.
    assert_eq!(
        original_history.subscribe().await?.snapshot.generation,
        generation
    );
    assert_eq!(session.generation(), generation);
    assert_eq!(server.read_request_counts().await.uploads, 1);
    check_final(&db)?;
    Ok(session.account())
}

fn check_final(db: &Connection) -> Result {
    let saved = stored(db)?;
    assert_eq!(saved["message_id"], Uuid::from_u128(B).to_string());
    let known: MessageKey = serde_json::from_value(saved["known_point"].clone())?;
    assert_eq!(known.message_id, Uuid::from_u128(B));
    assert_eq!(saved["created_at_us"], known.created_at_us);
    assert_eq!(saved["recorded_at"], B_ACK);
    Ok(())
}

fn check(kind: NewMark) -> Result {
    let mut scenario = config();
    scenario.history[0].count = 0;
    let mut f = Fixture::new(scenario)?;
    let account = f.run(race(&f, kind))??;
    f.close_client()?;
    check_final(&Connection::open(f.profile.path().join("state.sqlite"))?)?;
    f.reopen()?;
    f.run(async {
        let session = f.client().handle().session(account)?;
        let generation = fixture::online(&session).await?;
        fixture::caught_up(&session, generation).await?;
        assert_eq!(
            session
                .reading_state(channel())
                .and_then(|s| s.uploaded_point)
                .map(|k| k.message_id),
            Some(Uuid::from_u128(B))
        );
        badge(&session, Some(true), UnreadCount::Exact(1)).await?;
        check_final(&Connection::open(f.profile.path().join("state.sqlite"))?)
    })??;
    f.finish()
}

#[test]
fn held_upload_readback_preserves_the_newer_pending_resolver() -> Result {
    check(NewMark::Pending)
}

#[test]
fn held_upload_readback_preserves_the_newer_resolved_evidence() -> Result {
    check(NewMark::Resolved)
}

#[test]
fn held_upload_readback_revalidates_after_its_history_lookup() -> Result {
    check(NewMark::ResolvedDuringLookup)
}
