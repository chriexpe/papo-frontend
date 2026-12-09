//! Real REST hydration and gateway delivery through the bridge and Rune to the recorded `PageHost`.
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use papo_sdk::{
    ClientConfig, ClientHandle, ConnectionState, DataRoot, LoginRequest, RegisterRequest,
    SearchPage, SearchQuery, SearchResult, Session, UnixMicros, Uuid,
};
use papo_sdk_ui::SearchResults;
use papo_test_server::{Config, TestServer};
use rune::Runtime;
use serde_json::json;

use super::{CALLS, calls};
use crate::link_cards::player::{Consent, PlayerEvent};
use crate::message_media::received::{MediaAt, MediaSurface};
use crate::provider_players::PlayerKey;
use crate::sdk_bridge::{Bridge, Callback, Post, Profile};
use crate::shell::Shell;
use crate::shell::search::{Found, Place, Search};
use crate::web_view::{PageId, WebEvent};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const WAIT: Duration = Duration::from_secs(15);

struct Mailbox(mpsc::Sender<Callback<Shell>>);
impl Post<Shell> for Mailbox {
    fn post(&self, callback: Callback<Shell>) {
        let _ = self.0.send(callback);
    }
}

async fn accounts(client: &ClientHandle, server: &TestServer) -> Result<(Session, Session)> {
    let id = client
        .add_server(&server.base_url(), UnixMicros(0))
        .await?
        .id;
    let auth = client.auth(id)?;
    let login = |name: &'static str| {
        let auth = auth.clone();
        async move {
            let password = "A".repeat(20) + "a1!";
            auth.register(RegisterRequest {
                username: name.into(),
                password: password.clone(),
            })
            .await?;
            let session = auth
                .login(
                    LoginRequest {
                        username: name.into(),
                        password,
                    },
                    UnixMicros(0),
                )
                .await?;
            let mut connection = session.subscribe_connection();
            connection
                .wait_for(|status| status.state == ConnectionState::Online)
                .await?;
            Ok::<_, Box<dyn std::error::Error>>(session)
        }
    };
    Ok((login("source-a").await?, login("source-b").await?))
}

async fn search_page(
    server: &TestServer,
    session: &Session,
    channel: Uuid,
    id: u128,
) -> Result<(SearchPage, PlayerKey)> {
    let message = Uuid::from_u128(id);
    let embed = Uuid::from_u128(id + 300);
    let at = "2026-12-01T12:00:00Z";
    let text = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";
    server.seed_messages(&channel.to_string(), vec![serde_json::from_value(json!({
        "id": message.to_string(), "channel_id": channel.to_string(),
        "created_at": at, "author_id": session.account().user().to_string(), "content": text,
        "embeds": [{ "id": embed.to_string(), "fetch_method": "oembed", "provider": "YouTube",
            "url": text, "title": "Video", "video": {"url":"https://www.youtube.com/embed/aqz-KE-bpKQ"} }]
    }))?]).await?;
    server
        .set_search_results(
            session.account().user(),
            vec![SearchResult {
                r#type: Some("message".into()),
                channel_id: Some(channel.to_string()),
                id: Some(message.to_string()),
                created_at: Some(at.into()),
                content: Some(text.into()),
                ..Default::default()
            }],
        )
        .await?;
    let page = session
        .search(SearchQuery {
            contains_attachment: Some(false),
            ..Default::default()
        })?
        .page(None)
        .await?;
    assert_eq!(page.hits.len(), 1);
    Ok((
        page,
        PlayerKey {
            account: session.account(),
            channel,
            message,
            embed,
        },
    ))
}

fn until(
    rt: &mut Runtime<Shell>,
    inbox: &mpsc::Receiver<Callback<Shell>>,
    ready: impl Fn(&Shell) -> bool,
) -> Result<()> {
    let deadline = Instant::now() + WAIT;
    while !ready(&rt.state) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        rt.update_if(inbox.recv_timeout(remaining)?);
    }
    Ok(())
}

fn open_from_search(
    rt: &mut Runtime<Shell>,
    inbox: &mpsc::Receiver<Callback<Shell>>,
    page: SearchPage,
    key: PlayerKey,
    shown: Uuid,
) -> Result<PageId> {
    rt.update(move |shell, _| {
        assert_ne!(shown, key.channel);
        shell.tabs.show(
            Some(crate::timeline::TimelineKey {
                account: key.account,
                channel: shown,
            }),
            false,
        );
        let mut search = Search::new(key.account, Place::Server { channel: shown });
        search.found = Found::Ready(Box::new(SearchResults::first(&page)));
        shell.search = Some(search);
        shell.hydrate_visible_hits(0..1);
    });
    until(rt, inbox, |shell| {
        shell
            .search
            .as_ref()
            .is_some_and(|search| search.hydrated.message(key.message).is_some())
    })?;
    rt.update(move |shell, tx| {
        let at = MediaAt {
            surface: MediaSurface::Search,
            account: key.account,
            channel: key.channel,
            message: key.message,
            index: 0,
        };
        shell.player_event(at, key, PlayerEvent::Play, tx);
        shell.player_event(at, key, PlayerEvent::Consent(Consent::Once), tx);
    });
    let id = rt
        .state
        .players
        .store
        .page(key)
        .ok_or("missing native page")?;
    assert!(
        calls()
            .iter()
            .any(|call| call.starts_with(&format!("open {id} ")))
    );
    Ok(id)
}

fn closed(id: PageId) -> usize {
    calls()
        .iter()
        .filter(|call| **call == format!("close {id}"))
        .count()
}

fn assert_detached(
    runtime: &tokio::runtime::Runtime,
    session: &Session,
    channel: Uuid,
) -> Result<()> {
    let snapshot = runtime
        .block_on(async { session.history(channel).await?.subscribe().await })
        .map(|s| s.snapshot)?;
    assert!(
        snapshot.messages.is_empty()
            && snapshot.chunks.is_empty()
            && snapshot.pins.as_ref().is_none_or(imbl::Vector::is_empty)
    );
    Ok(())
}

#[test]
fn detached_players_follow_their_own_channel_and_account_beyond_search() -> Result<()> {
    CALLS.with_borrow_mut(Vec::clear);
    let directory = tempfile::tempdir()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let server = runtime.block_on(TestServer::start(Config::default()))?;
    let (outbox, inbox) = mpsc::channel();
    let bridge = Bridge::start(
        Profile {
            root: DataRoot::new(directory.path()),
            secrets: Arc::new(papo_sdk::secret::test_store::ScriptedSecretStore::default()),
            config: ClientConfig {
                insecure_loopback: true,
                ..ClientConfig::default()
            },
        },
        Arc::new(Mailbox(outbox)),
    )?;
    let mut rt = crate::shell::tests::app();
    until(&mut rt, &inbox, |shell| shell.sdk.is_some())?;
    let (send, receive) = mpsc::sync_channel(1);
    rt.state
        .sdk
        .as_ref()
        .ok_or("missing bridge")?
        .run(move |client| async move {
            let _ = send.send(client);
        });
    let client = receive.recv_timeout(WAIT)?;
    let (a, b, shown, first, second, another) = runtime.block_on(async {
        let (a, b) = accounts(&client, &server).await?;
        let shown: Uuid = server
            .create_channel("conversation")
            .await?
            .id
            .ok_or("shown channel")?
            .parse()?;
        let channel: Uuid = server
            .create_channel("video-search")
            .await?
            .id
            .ok_or("channel")?
            .parse()?;
        for session in [&a, &b] {
            session
                .subscribe_resources()
                .wait_for(|r| r.channels.get(channel).is_some())
                .await?;
        }
        let first = search_page(&server, &a, channel, 301).await?;
        let second = search_page(&server, &b, channel, 302).await?;
        let another = search_page(&server, &a, channel, 303).await?;
        Ok::<_, Box<dyn std::error::Error>>((a, b, shown, first, second, another))
    })?;
    // Settle registry delivery before the user opens the two result panels.
    while let Ok(update) = inbox.recv_timeout(Duration::from_millis(100)) {
        rt.update_if(update);
    }
    rt.update(|shell, tx| {
        shell.start_web_views();
        shell.web_event(WebEvent::Ready, tx);
    });
    let (first_page, key_a) = first;
    let page_a = open_from_search(&mut rt, &inbox, first_page, key_a, shown)?;
    let (second_page, key_b) = second;
    let page_b = open_from_search(&mut rt, &inbox, second_page, key_b, shown)?;
    rt.update(|shell, _| shell.search = None);
    // Both detached payloads stay outside the paged history. No visible window holds either.
    for session in [&a, &b] {
        assert_detached(&runtime, session, key_a.channel)?;
    }
    runtime.block_on(server.set_message_embeds(&key_a.message.to_string(), vec![]))?;
    until(&mut rt, &inbox, |shell| {
        shell.players.store.page(key_a).is_none()
    })?;
    assert_eq!((closed(page_a), closed(page_b)), (1, 0));
    assert_eq!(rt.state.players.store.page(key_b), Some(page_b));

    let (other_page, key_other) = another;
    let other = open_from_search(&mut rt, &inbox, other_page, key_other, shown)?;
    runtime.block_on(client.remove_account(a.account()))?;
    until(&mut rt, &inbox, |shell| {
        shell.players.store.page(key_other).is_none()
    })?;
    assert_eq!((closed(page_a), closed(other), closed(page_b)), (1, 1, 0));
    assert_eq!(rt.state.players.store.page(key_b), Some(page_b));
    assert!(!rt.state.player_source_lost(key_a, page_a));
    assert!(!rt.state.player_source_lost(key_other, other));
    runtime.block_on(server.delete_message(&key_b.message.to_string()))?;
    until(&mut rt, &inbox, |shell| {
        shell.players.store.page(key_b).is_none()
    })?;
    assert_eq!((closed(page_a), closed(other), closed(page_b)), (1, 1, 1));
    bridge.shutdown();
    drop((rt, inbox, a, b, client));
    runtime.block_on(server.shutdown())?;
    Ok(())
}
