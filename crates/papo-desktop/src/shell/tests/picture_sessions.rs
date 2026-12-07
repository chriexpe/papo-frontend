//! Real SDK picture broadcasts and session replacement delivered to the headless shell.

use std::sync::{Arc, mpsc};
use std::time::Duration;

use papo_sdk::secret::test_store::ScriptedSecretStore;
use papo_sdk::{
    AuthService, Client, ClientConfig, ConnectionState, DataRoot, LoginRequest, MediaSource,
    RegisterRequest, Session, UnixMicros, Uuid,
};
use papo_test_server::{Config, EncodedMedia, TestServer};
use rune::Runtime;

use super::{Shell, app};
use crate::avatar_photos::AvatarOwner;
use crate::sdk_bridge::{Callback, Post, Updates};

struct Mailbox(mpsc::Sender<Callback<Shell>>);
impl Post<Shell> for Mailbox {
    fn post(&self, callback: Callback<Shell>) {
        let _ = self.0.send(callback);
    }
}

#[track_caller]
fn deliver(ui: &mut Runtime<Shell>, rx: &mpsc::Receiver<Callback<Shell>>) {
    let update = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    ui.update(move |shell, tx| {
        update(shell, tx);
    });
}

async fn sign_in(auth: &AuthService) -> Session {
    let session = auth
        .login(
            LoginRequest {
                username: "pictures".into(),
                password: "Aqwertyuiopasdfgh!".into(),
            },
            UnixMicros(0),
        )
        .await
        .unwrap();
    let mut status = session.subscribe_connection();
    tokio::time::timeout(
        Duration::from_secs(5),
        status.wait_for(|status| status.state == ConnectionState::Online),
    )
    .await
    .unwrap()
    .unwrap();
    session
}

#[test]
fn replacement_session_receives_its_own_changes_after_late_callbacks() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let server = runtime
        .block_on(TestServer::start(Config::default()))
        .unwrap();
    let profile = tempfile::tempdir().unwrap();
    let mut client = Client::open(
        DataRoot::new(profile.path()),
        Arc::new(ScriptedSecretStore::default()),
        ClientConfig {
            insecure_loopback: true,
            ..ClientConfig::default()
        },
    )
    .unwrap();
    let handle = client.handle();
    let server_id = runtime
        .block_on(handle.add_server(&server.base_url(), UnixMicros(0)))
        .unwrap()
        .id;
    let auth = handle.auth(server_id).unwrap();
    runtime
        .block_on(auth.register(RegisterRequest {
            username: "pictures".into(),
            password: "Aqwertyuiopasdfgh!".into(),
        }))
        .unwrap();
    let old = runtime.block_on(sign_in(&auth));
    let account = old.account();
    let (tx, rx) = mpsc::channel();
    let watch = runtime.spawn(super::super::avatar_reads::watch(
        handle.clone(),
        Updates::for_test(Arc::new(Mailbox(tx))),
    ));
    let mut ui = app();
    deliver(&mut ui, &rx);
    let whose = (account, AvatarOwner::User(account.user()));
    let other = (account, AvatarOwner::Webhook(Uuid::nil()));
    let old_ticket = ui.state.pictures.ask_avatar(&whose).unwrap();
    ui.state.pictures.ask_avatar(&other);
    let avatar = MediaSource::UserAvatar {
        user: account.user(),
    };
    runtime
        .block_on(server.set_encoded_media(EncodedMedia {
            path: format!("/users/{}/avatar", account.user()),
            bytes: vec![1, 2, 3],
            users: std::collections::BTreeSet::default(),
            etag: None,
            status: 200,
            content_range: None,
            ranges: false,
        }))
        .unwrap();
    runtime.block_on(old.media().fetch(avatar.clone())).unwrap();
    // Leave the old read's UI callback queued while the same saved identity is reinstalled.
    runtime.block_on(handle.remove_account(account)).unwrap();
    let next = runtime.block_on(sign_in(&handle.auth(server_id).unwrap()));
    assert!(old.is_closed());
    assert_eq!(next.account(), account);
    while ui.state.pictures.session(account).is_none() {
        deliver(&mut ui, &rx);
    }
    assert_eq!(ui.state.pictures.changed(account, None), []);
    let ticket = ui.state.pictures.ask_avatar(&whose).unwrap();
    let other_ticket = ui.state.pictures.ask_avatar(&other).unwrap();
    ui.state
        .pictures
        .landed_avatar(&whose, old_ticket, None, true);
    assert_eq!(ui.state.pictures.retry(account), []);
    let mut changed = next.media().changed_sources();
    runtime
        .block_on(next.media().fetch(avatar.clone()))
        .unwrap();
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), async {
            while changed.recv().await.unwrap() != avatar {}
        })
        .await
        .expect("the replacement session published the new avatar grant");
    });
    deliver(&mut ui, &rx);
    ui.state.pictures.landed_avatar(&whose, ticket, None, true);
    ui.state
        .pictures
        .landed_avatar(&other, other_ticket, None, true);
    assert_eq!(ui.state.pictures.retry(account), [other.1]);
    watch.abort();
    client.shutdown().unwrap();
    runtime.block_on(server.shutdown()).unwrap();
}
