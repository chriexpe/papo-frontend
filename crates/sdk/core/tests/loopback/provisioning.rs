//! Original discovery, authenticated setup-once creation and separate ordinary onboarding.

use papo_sdk::{
    ApiError, ApiProblemKind, AuthFailure, ClientError, CreateServerRequest, DiscoveryFailure,
    LoginRequest, LoginServerRequest, RegisterRequest, ServerSetupError, ServerSetupResult,
    SetupCredentialCleanup, UnixMicros, secret::test_store::Operation,
};
use papo_test_server::Config;

use super::fixture::{Fixture, Result, online, password};

pub(super) fn fresh() -> Config {
    Config {
        server_exists: false,
        ..Config::default()
    }
}

pub(super) fn credentials() -> LoginRequest {
    LoginRequest {
        username: "setup-owner".into(),
        password: password(0),
    }
}

pub(super) fn request() -> CreateServerRequest {
    CreateServerRequest {
        name: "Initial server".into(),
        public: Some(true),
        ..Default::default()
    }
}

pub(super) async fn prepared(fixture: &Fixture) -> Result<papo_sdk::ServerSetup> {
    let setup = fixture
        .client()
        .handle()
        .prepare_server_setup(&fixture.server().base_url())
        .await?;
    setup
        .register_owner(RegisterRequest {
            username: credentials().username,
            password: credentials().password,
        })
        .await?;
    Ok(setup)
}

pub(super) fn nothing_persisted(fixture: &Fixture) {
    let registry = fixture.client().handle().subscribe_registry();
    assert_eq!(registry.borrow().servers, [] as [papo_sdk::SavedServer; 0]);
    assert_eq!(registry.borrow().accounts, [] as [papo_sdk::SavedAccount; 0]);
    assert_eq!(fixture.store.calls(Operation::Write), 0);
    assert_eq!(fixture.store.calls(Operation::Read), 0);
}

#[test]
fn only_exact_unconfigured_discovery_admits_a_capability() -> Result {
    let fixture = Fixture::new(Config::default())?;
    fixture.run(async {
        assert!(matches!(
            fixture
                .client()
                .handle()
                .prepare_server_setup(&fixture.server().base_url())
                .await,
            Err(ServerSetupError::AlreadyConfigured)
        ));
        fixture
            .server()
            .fail_next_rest("GET", "/server", 503)
            .await?;
        let Err(ServerSetupError::Discovery(error)) = fixture
            .client()
            .handle()
            .prepare_server_setup(&fixture.server().base_url())
            .await
        else {
            return Err("expected classified discovery refusal".into());
        };
        assert_eq!(
            DiscoveryFailure::classify(&error),
            Some(DiscoveryFailure::Unreachable)
        );
        let counts = fixture.server().setup_request_counts().await;
        assert_eq!(
            (counts.registrations, counts.logins, counts.creations),
            (0, 0, 0)
        );
        nothing_persisted(&fixture);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn new_owner_setup_preserves_private_defaults_and_requires_separate_sign_in() -> Result {
    let fixture = Fixture::new(fresh())?;
    fixture.run(async {
        let handle = fixture.client().handle();
        let setup = prepared(&fixture).await?;
        let expected = setup.server_id();
        let result = setup
            .provision(
                credentials(),
                CreateServerRequest {
                    public: None,
                    password: Some(password(1)),
                    ..request()
                },
            )
            .await?;
        let ServerSetupResult::Created(created) = result.result else {
            return Err("expected acknowledged creation".into());
        };
        assert_eq!(result.server, expected);
        assert_eq!(result.credentials, SetupCredentialCleanup::Revoked);
        assert_eq!(fixture.server().active_sessions("setup-owner").await, 0);
        assert!(setup.is_consumed());
        nothing_persisted(&fixture);
        assert!(matches!(
            setup.provision(credentials(), request()).await,
            Err(ServerSetupError::Consumed)
        ));
        let added = handle
            .add_server(&fixture.server().base_url(), UnixMicros(0))
            .await?;
        assert_eq!(added.id, expected);
        assert!(
            !added.discovery.public,
            "omitted visibility reaches the backend unchanged"
        );
        let auth = handle.auth(added.id)?;
        let error = match auth.login(credentials(), UnixMicros(0)).await {
            Ok(_) => return Err("private access must precede ordinary sign-in".into()),
            Err(error) => error,
        };
        assert_eq!(
            AuthFailure::classify(&error),
            Some(AuthFailure::ServerAccessRequired)
        );
        auth.server_login(LoginServerRequest {
            server_password: password(1),
        })
        .await?;
        let session = auth.login(credentials(), UnixMicros(0)).await?;
        online(&session).await?;
        assert_eq!(session.account().server(), expected);
        assert_eq!(Some(session.account().user().to_string()), created.owner_id);
        assert_eq!(fixture.store.calls(Operation::Write), 1);
        assert_eq!(
            session
                .auth()
                .connected_devices()
                .await?
                .value
                .connections
                .unwrap()
                .len(),
            1
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn separate_discovery_capabilities_race_at_the_backend_singleton() -> Result {
    let fixture = Fixture::new(fresh())?;
    fixture.run(async {
        let first = prepared(&fixture).await?;
        let second = fixture
            .client()
            .handle()
            .prepare_server_setup(&fixture.server().base_url())
            .await?;
        assert_eq!(first.server_id(), second.server_id());
        let (one, two) = tokio::join!(
            first.provision(credentials(), request()),
            second.provision(credentials(), request())
        );
        let outcomes = [one?, two?];
        assert_eq!(
            outcomes
                .iter()
                .filter(|value| matches!(value.result, ServerSetupResult::Created(_)))
                .count(),
            1
        );
        assert_eq!(
            outcomes
                .iter()
                .filter(|value| matches!(value.result, ServerSetupResult::AlreadyConfigured))
                .count(),
            1
        );
        assert!(
            outcomes
                .iter()
                .all(|value| value.credentials == SetupCredentialCleanup::Revoked)
        );
        let counts = fixture.server().setup_request_counts().await;
        assert_eq!(
            (
                counts.registrations,
                counts.logins,
                counts.creations,
                counts.created,
                counts.logouts
            ),
            (1, 2, 2, 1, 2)
        );
        assert_eq!(fixture.server().active_sessions("setup-owner").await, 0);
        nothing_persisted(&fixture);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn release_and_backend_refusal_never_replay_or_install_a_session() -> Result {
    let fixture = Fixture::new(fresh())?;
    fixture.run(async {
        let setup = prepared(&fixture).await?;
        let clone = setup.clone();
        let result = setup
            .provision(
                credentials(),
                CreateServerRequest {
                    name: String::new(),
                    ..request()
                },
            )
            .await?;
        assert!(matches!(
            result.result,
            ServerSetupResult::Rejected(ClientError::Api(ApiError::Problem { status: 400, .. }))
        ));
        assert_eq!(result.credentials, SetupCredentialCleanup::Revoked);
        assert!(matches!(
            clone.provision(credentials(), request()).await,
            Err(ServerSetupError::Consumed)
        ));
        let fresh = fixture
            .client()
            .handle()
            .prepare_server_setup(&fixture.server().base_url())
            .await?;
        fresh.release();
        assert!(matches!(
            fresh
                .register_owner(RegisterRequest {
                    username: "unused-owner".into(),
                    password: password(0)
                })
                .await,
            Err(ServerSetupError::Consumed)
        ));
        assert!(matches!(
            fresh.provision(credentials(), request()).await,
            Err(ServerSetupError::Consumed)
        ));
        let counts = fixture.server().setup_request_counts().await;
        assert_eq!(
            (
                counts.registrations,
                counts.logins,
                counts.creations,
                counts.created
            ),
            (1, 1, 1, 0)
        );
        nothing_persisted(&fixture);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn bootstrap_authentication_failure_and_unauthenticated_creation_stay_distinct() -> Result {
    let fixture = Fixture::new(fresh())?;
    fixture.run(async {
        let raw = papo_api::RestClient::loopback(&fixture.server().base_url())?;
        assert!(matches!(raw.create_server(&request()).await,
            Err(ApiError::Problem { status: 401, problem }) if problem.kind() == ApiProblemKind::Unauthorized));
        let setup = prepared(&fixture).await?;
        let result = setup.provision(LoginRequest { password: password(2), ..credentials() }, request()).await?;
        let ServerSetupResult::AuthenticationFailed(error) = result.result else {
            return Err("expected bootstrap authentication refusal".into());
        };
        assert_eq!(AuthFailure::classify(&error), Some(AuthFailure::InvalidCredentials));
        assert_eq!(result.credentials, SetupCredentialCleanup::NotRequired);
        let counts = fixture.server().setup_request_counts().await;
        assert_eq!((counts.creations, counts.created, counts.logouts), (1, 0, 0));
        nothing_persisted(&fixture);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
