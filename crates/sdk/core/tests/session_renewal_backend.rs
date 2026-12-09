//! Session renewal against the actual pinned Go refresh handler and its reuse rule on
//! disposable PostgreSQL. The backend's token lifetime (24 h) is fixed, so expiry itself is
//! proved on the loopback fixture's virtual clock; this proves what that fixture models.
#![cfg(feature = "test-support")]

use papo_api::{
    CredentialSnapshot, RestClient,
    wire::{CreateServerRequest, LoginRequest, RegisterRequest},
};
use papo_sdk::{
    AuthState, Client, ClientConfig, ConnectionState, ConnectionStatus, DataRoot, Session,
    UnixMicros,
    secret::{SecretKey, test_store::ScriptedSecretStore},
};
use std::{sync::Arc, time::Duration};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Past the backend's `RefreshGracePeriod` (one minute): a replaced cookie presented
/// after this revokes every session of the user.
const PAST_GRACE: Duration = Duration::from_secs(65);

async fn online(session: &Session) -> Result<papo_sdk::Generation> {
    let mut connection = session.subscribe_connection();
    loop {
        let status = *connection.borrow_and_update();
        if status.generation == session.generation() && status.state == ConnectionState::Online {
            return Ok(status.generation);
        }
        connection.changed().await?;
    }
}

fn stored(client: &Client, store: &ScriptedSecretStore, session: &Session) -> Result<Vec<u8>> {
    let registry = client.handle().subscribe_registry();
    let account = registry
        .borrow()
        .accounts
        .iter()
        .find(|account| account.id == session.account())
        .cloned()
        .ok_or("account saved")?;
    Ok(store
        .credential_snapshot(SecretKey::new(account.id, account.credential_generation))?
        .ok_or("credential stored")?
        .expose_bytes()
        .to_vec())
}

/// Creates the server on a fresh backend, as its first user would; the full proof suite's
/// earlier steps have already done so.
async fn ensure_server(address: &str, password: &str) -> Result {
    let raw = RestClient::loopback(address)?;
    if raw.server().await.is_ok() {
        return Ok(());
    }
    raw.register(&RegisterRequest {
        username: "renewalowner".into(),
        password: password.into(),
    })
    .await?;
    raw.login(&LoginRequest {
        username: "renewalowner".into(),
        password: password.into(),
    })
    .await?;
    raw.create_server(&CreateServerRequest {
        name: "renewal-proof".into(),
        public: Some(true),
        ..CreateServerRequest::default()
    })
    .await?;
    Ok(())
}

fn open(directory: &std::path::Path, store: &Arc<ScriptedSecretStore>) -> Result<Client> {
    Ok(Client::open(
        DataRoot::new(directory),
        store.clone(),
        ClientConfig {
            insecure_loopback: true,
            ..ClientConfig::default()
        },
    )?)
}

#[test]
#[ignore = "requires isolated pinned Go/PostgreSQL and waits out the one-minute grace; run scripts/papo-backend-proof.py"]
fn the_pinned_backend_rotates_in_place_and_never_sees_the_replaced_cookie() -> Result {
    let address = std::env::var("PAPO_BACKEND_PROOF_ADDRESS")?;
    let password = std::env::var("PAPO_PROOF_PASSWORD")?;
    let directory = tempfile::tempdir()?;
    let store = Arc::new(ScriptedSecretStore::default());
    let mut client = open(directory.path(), &store)?;
    let (account, renewed) = client.block_on(async {
        tokio::time::timeout(Duration::from_secs(150), async {
            ensure_server(&address, &password).await?;
            let server = client
                .handle()
                .add_server(&address, UnixMicros(0))
                .await?
                .id;
            // A fresh user per run: the proof database outlives a single test.
            let username = format!("renewal{}", std::process::id());
            let auth = client.handle().auth(server)?;
            auth.register(RegisterRequest {
                username: username.clone(),
                password: password.clone(),
            })
            .await?;
            let session = auth
                .login(
                    LoginRequest {
                        username,
                        password: password.clone(),
                    },
                    UnixMicros(0),
                )
                .await?;
            let generation = online(&session).await?;
            let replaced = stored(&client, &store, &session)?;
            session.auth().refresh().await?;
            let renewed = stored(&client, &store, &session)?;
            let (replaced, renewed_snapshot) = (
                CredentialSnapshot::import(&replaced)?,
                CredentialSnapshot::import(&renewed)?,
            );
            assert!(
                !renewed_snapshot.same_session(&replaced),
                "rotated and stored"
            );
            assert_eq!(
                *session.subscribe_connection().borrow(),
                ConnectionStatus {
                    generation,
                    state: ConnectionState::Online
                }
            );
            tokio::time::sleep(PAST_GRACE).await;
            // The generation's requests carry the new cookie: the backend would have revoked
            // every session (and this request) had any of them presented the replaced one.
            let devices = session.auth().connected_devices().await?;
            assert_eq!(devices.value.connections.as_ref().map(Vec::len), Some(1));
            assert_eq!(session.generation(), generation);
            // What recovery after a lost answer relies on: refresh turns the replaced cookie,
            // long past its grace, into the current token instead of treating it as reuse.
            let stale = RestClient::loopback_from_snapshot(&address, &replaced)?;
            stale.refresh().await?;
            assert!(stale.credential_snapshot()?.same_session(&renewed_snapshot));
            let after = session.auth().connected_devices().await?;
            assert_eq!(after.value.connections.as_ref().map(Vec::len), Some(1));
            Ok::<_, Box<dyn std::error::Error>>((session.account(), renewed))
        })
        .await?
    })??;
    client.shutdown()?;
    drop(client);
    // The stored rotation is what a restart restores.
    let mut client = open(directory.path(), &store)?;
    client.block_on(async {
        tokio::time::timeout(Duration::from_secs(30), async {
            let session = client.handle().wait_for_session(account).await?;
            online(&session).await?;
            assert_eq!(session.auth().state(), AuthState::Ready);
            let restored = CredentialSnapshot::import(&stored(&client, &store, &session)?)?;
            assert!(restored.same_session(&CredentialSnapshot::import(&renewed)?));
            session.auth().connected_devices().await?;
            Ok::<_, Box<dyn std::error::Error>>(())
        })
        .await?
    })??;
    client.shutdown()?;
    Ok(())
}
