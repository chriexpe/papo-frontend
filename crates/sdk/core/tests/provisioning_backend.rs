//! Initial setup on a fresh pinned Go/PostgreSQL instance, before the ordinary proof accounts exist.
#![cfg(feature = "test-support")]

use papo_sdk::{
    ApiError, ApiProblemKind, Client, ClientConfig, ClientError, ClientHandle, ConnectionState,
    CreateServerRequest, DataRoot, DiscoveryFailure, LoginRequest, RegisterRequest, ServerId,
    ServerSetupError, ServerSetupResult, SetupCredentialCleanup, UnixMicros,
    secret::test_store::{Operation, ScriptedSecretStore},
};
use std::{sync::Arc, time::Duration};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

#[path = "provisioning_backend/cancellation.rs"]
mod cancellation;

#[test]
#[ignore = "requires fresh pinned Go/PostgreSQL; run first through scripts/papo-backend-proof.py"]
fn initial_setup_uses_actual_bootstrap_auth_singleton_and_separate_onboarding() -> Result {
    let address = std::env::var("PAPO_BACKEND_PROOF_ADDRESS")?;
    let password = std::env::var("PAPO_PROOF_PASSWORD")?;
    cancellation::prove(&address, &password)?;
    let directory = tempfile::tempdir()?;
    let store = Arc::new(ScriptedSecretStore::default());
    let mut client = Client::open(
        DataRoot::new(directory.path()),
        store.clone(),
        ClientConfig {
            insecure_loopback: true,
            ..ClientConfig::default()
        },
    )?;
    client.block_on(async {
        tokio::time::timeout(Duration::from_secs(30), async {
            prove(&client, &store, &address, &password).await
        })
        .await?
    })??;
    let report = client.shutdown()?;
    assert!(report.reads_drained && report.state.finished && report.shared.finished);
    Ok(())
}

async fn prove(
    client: &Client,
    store: &ScriptedSecretStore,
    address: &str,
    password: &str,
) -> Result {
    cancellation::release(address).await?;
    let handle = client.handle();
    let (expected_server, owner) = register_initial_owner(&handle, address, password).await?;
    assert_eq!(
        handle.subscribe_registry().borrow().servers,
        [] as [papo_sdk::SavedServer; 0]
    );
    assert_eq!(
        handle.subscribe_registry().borrow().accounts,
        [] as [papo_sdk::SavedAccount; 0]
    );
    assert_eq!(store.calls(Operation::Write), 0);
    race_creation(&handle, address, password, expected_server, &owner).await?;
    assert_eq!(store.calls(Operation::Write), 0);
    assert_eq!(
        handle.subscribe_registry().borrow().accounts,
        [] as [papo_sdk::SavedAccount; 0]
    );
    assert!(matches!(
        handle.prepare_server_setup(address).await,
        Err(ServerSetupError::AlreadyConfigured)
    ));
    ordinary_sign_in(&handle, store, address, password, expected_server, &owner).await
}

fn request() -> CreateServerRequest {
    CreateServerRequest {
        name: "Cursor proof".into(),
        public: Some(true),
        ..Default::default()
    }
}

fn login(password: &str) -> LoginRequest {
    LoginRequest {
        username: "cursorproof".into(),
        password: password.into(),
    }
}

async fn register_initial_owner(
    handle: &ClientHandle,
    address: &str,
    password: &str,
) -> Result<(ServerId, String)> {
    let error = handle.discover(address).await.unwrap_err();
    assert_eq!(
        DiscoveryFailure::classify(&error),
        Some(DiscoveryFailure::NotSetUp)
    );
    let anonymous = papo_api::RestClient::loopback(address)?;
    assert!(
        matches!(
            anonymous.create_server(&request()).await,
            Err(ApiError::Problem { status: 401, .. })
        ),
        "setup still requires the pinned JWT middleware"
    );

    let first = handle.prepare_server_setup(address).await?;
    let expected_server = first.server_id();
    let registered = first
        .register_owner(RegisterRequest {
            username: "cursorproof".into(),
            password: password.into(),
        })
        .await?;
    let owner = registered.id.ok_or("initial owner identity")?;
    let refused = first
        .provision(
            login(password),
            CreateServerRequest {
                public: None,
                password: Some(String::new()),
                ..request()
            },
        )
        .await?;
    assert!(
        matches!(&refused.result, ServerSetupResult::Rejected(ClientError::Api(ApiError::Problem { status: 400, problem }))
        if problem.kind() == ApiProblemKind::InvalidParam),
        "omitted visibility keeps the private default for an explicitly empty password: {:?}",
        refused.result
    );
    assert_eq!(refused.credentials, SetupCredentialCleanup::Revoked);
    assert!(matches!(
        first.provision(login(password), request()).await,
        Err(ServerSetupError::Consumed)
    ));
    Ok((expected_server, owner))
}

async fn race_creation(
    handle: &ClientHandle,
    address: &str,
    password: &str,
    expected_server: ServerId,
    owner: &str,
) -> Result {
    let one = handle.prepare_server_setup(address).await?;
    let two = handle.prepare_server_setup(address).await?;
    let (one, two) = tokio::join!(
        one.provision(login(password), request()),
        two.provision(login(password), request())
    );
    let outcomes = [one?, two?];
    let mut acknowledged = 0;
    let mut already_configured = 0;
    for outcome in outcomes {
        assert_eq!(outcome.server, expected_server);
        assert_eq!(outcome.credentials, SetupCredentialCleanup::Revoked);
        match outcome.result {
            ServerSetupResult::Created(response) => {
                acknowledged += 1;
                assert_eq!(response.owner_id.as_deref(), Some(owner));
                assert!(
                    response
                        .id
                        .as_deref()
                        .is_some_and(|id| id.parse::<papo_sdk::Uuid>().is_ok())
                );
            }
            ServerSetupResult::AlreadyConfigured => already_configured += 1,
            result => return Err(format!("unexpected pinned setup outcome: {result:?}").into()),
        }
    }
    assert_eq!((acknowledged, already_configured), (1, 1));
    Ok(())
}

async fn ordinary_sign_in(
    handle: &ClientHandle,
    store: &ScriptedSecretStore,
    address: &str,
    password: &str,
    expected_server: ServerId,
    owner: &str,
) -> Result {
    let added = handle.add_server(address, UnixMicros(0)).await?;
    assert_eq!(added.id, expected_server);
    assert!(added.discovery.public);
    let session = handle
        .auth(added.id)?
        .login(login(password), UnixMicros(0))
        .await?;
    let mut connection = session.subscribe_connection();
    loop {
        let status = *connection.borrow_and_update();
        if status.generation == session.generation() && status.state == ConnectionState::Online {
            break;
        }
        connection.changed().await?;
    }
    assert_eq!(session.account().user().to_string(), owner);
    assert_eq!(session.account().server(), expected_server);
    assert_eq!(store.calls(Operation::Write), 1);
    assert_eq!(
        session
            .auth()
            .connected_devices()
            .await?
            .value
            .connections
            .ok_or("connections")?
            .len(),
        1,
        "every setup-only connection was revoked before ordinary sign-in"
    );
    session.auth().logout().await?;
    Ok(())
}
