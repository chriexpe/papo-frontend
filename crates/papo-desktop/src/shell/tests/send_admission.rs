//! Whether a failed Send comes back to the field, against a real SDK outbox: a definite
//! refusal and a refusal the SDK settles as never admitted come back; a send the outbox holds,
//! or one that cannot be settled, stays out, so a second Send never sends it twice.

use std::sync::Arc;
use std::time::Duration;

use papo_sdk::secret::test_store::ScriptedSecretStore;
use papo_sdk::{
    Client, ClientConfig, ConnectionState, DataRoot, LoginRequest, MessageTarget, OutgoingError,
    OutgoingMessage, RegisterRequest, Session, UnixMicros, Uuid,
};
use papo_test_server::{Config, TestServer};

use crate::shell::composer::admitted_anyway;

fn message(text: &str) -> OutgoingMessage {
    OutgoingMessage {
        content: text.into(),
        ..OutgoingMessage::default()
    }
}

/// A signed-in session on a loopback server and a text channel of it; the client and server
/// stay alive while the returned values are held. The client opens outside any runtime.
fn signed_in(
    runtime: &tokio::runtime::Runtime,
) -> (TestServer, tempfile::TempDir, Client, Session, Uuid) {
    let server = runtime
        .block_on(TestServer::start(Config::default()))
        .unwrap();
    let profile = tempfile::tempdir().unwrap();
    let client = Client::open(
        DataRoot::new(profile.path()),
        Arc::new(ScriptedSecretStore::default()),
        ClientConfig {
            insecure_loopback: true,
            ..ClientConfig::default()
        },
    )
    .unwrap();
    let handle = client.handle();
    let (session, channel) = runtime.block_on(async {
        let server_id = handle
            .add_server(&server.base_url(), UnixMicros(0))
            .await
            .unwrap()
            .id;
        let auth = handle.auth(server_id).unwrap();
        let credentials = || ("admission".to_owned(), "Aqwertyuiopasdfgh!".to_owned());
        let (username, password) = credentials();
        auth.register(RegisterRequest { username, password })
            .await
            .unwrap();
        let channel = server
            .create_channel("admission")
            .await
            .unwrap()
            .id
            .unwrap()
            .parse()
            .unwrap();
        let (username, password) = credentials();
        let session = auth
            .login(LoginRequest { username, password }, UnixMicros(0))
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
        (session, channel)
    });
    (server, profile, client, session, channel)
}

#[test]
fn only_a_send_the_outbox_does_not_hold_comes_back_to_the_field() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (_server, _profile, client, session, channel) = signed_in(&runtime);
    runtime.block_on(async {
        let composer = session.outgoing().composer(channel);

        // A definite refusal comes back without asking the outbox.
        let local = Uuid::from_u128(1);
        assert!(!admitted_anyway(&session, local, &OutgoingError::StaleDraft).await);

        // Refused inside the transaction: the error alone is uncertain, the outbox says no.
        let local = Uuid::from_u128(2);
        let orphan = OutgoingMessage {
            reply_to: Some(MessageTarget::Local(Uuid::from_u128(99))),
            ..message("a reply to nothing")
        };
        let error = composer
            .send(1, local, orphan, UnixMicros(1))
            .await
            .unwrap_err();
        assert!(
            !admitted_anyway(&session, local, &error).await,
            "comes back"
        );

        // An identity the outbox holds stays there, whatever the error said.
        let local = Uuid::from_u128(3);
        composer
            .send(2, local, message("admitted"), UnixMicros(2))
            .await
            .unwrap();
        let error = composer
            .send(3, local, message("same identity"), UnixMicros(3))
            .await
            .unwrap_err();
        assert!(matches!(error, OutgoingError::AlreadyExists));
        assert!(admitted_anyway(&session, local, &error).await, "stays out");

        // Once the session has closed nothing can be settled: it stays out of the field.
        let account = session.account();
        client.handle().remove_account(account).await.unwrap();
        let error = OutgoingError::Session(papo_sdk::ClientError::Closed);
        assert!(admitted_anyway(&session, Uuid::from_u128(4), &error).await);
    });
    drop(session);
    drop(client);
}
