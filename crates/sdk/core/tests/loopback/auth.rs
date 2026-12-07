//! Verifies typed auth policy through loopback routes; credentials remain runtime-derived and unformatted.

use papo_api::wire::{
    DropConnectionRequest, LoginRequest, LoginServerRequest, PasswordResetConsumeRequest,
    RegisterRequest,
};
use papo_sdk::{
    AuthFailure, AuthState, ClientError, ConnectionState, ConnectionStatus, SessionEventError,
    UnixMicros,
};
use papo_test_server::{Config, Failure, RestStep};

use super::fixture::{Fixture, Result, login, online, password, register};

#[test]
fn private_server_gate_login_refresh_and_logout_follow_public_auth_states() -> Result {
    let fixture = Fixture::new(Config {
        public: false,
        server_password: Some(password(2)),
        ..Config::default()
    })?;
    fixture.run(async {
        let handle = fixture.client().handle();
        let server = handle
            .add_server(&fixture.server().base_url(), UnixMicros(0))
            .await?
            .id;
        let auth = handle.auth(server)?;
        assert!(register(&auth, "private-user").await.is_err());
        assert_eq!(auth.state(), AuthState::NeedsServerPassword);
        auth.server_login(LoginServerRequest {
            server_password: password(2),
        })
        .await?;
        assert_eq!(auth.state(), AuthState::SignedOut);
        register(&auth, "private-user").await?;
        let session = login(&auth, "private-user").await?;
        assert_eq!(auth.state(), AuthState::Ready);
        let generation = online(&session).await?;
        let account_auth = session.auth();
        let before = account_auth.connected_devices().await?;
        assert_eq!(before.value.connections.as_ref().map(Vec::len), Some(1));
        account_auth.refresh().await?;
        // Rotation keeps the connection: same generation, still online, results still current.
        assert_eq!(
            *session.subscribe_connection().borrow(),
            ConnectionStatus {
                generation,
                state: ConnectionState::Online
            }
        );
        assert_eq!(account_auth.state(), AuthState::Ready);
        assert!(session.current(before).is_ok());
        let after = account_auth.connected_devices().await?;
        assert_eq!(after.value.connections.as_ref().map(Vec::len), Some(1));
        let mut events = session.subscribe_events();
        account_auth.logout().await?;
        assert_eq!(account_auth.state(), AuthState::SignedOut);
        assert!(session.is_closed());
        assert!(matches!(
            events.next().await,
            Err(SessionEventError::Closed)
        ));
        assert!(matches!(
            account_auth.connected_devices().await,
            Err(ClientError::Closed)
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn password_reset_is_single_use_and_replaces_the_accepted_password() -> Result {
    let fixture = Fixture::new(Config::default())?;
    fixture.run(async {
        let handle = fixture.client().handle();
        let server = handle
            .add_server(&fixture.server().base_url(), UnixMicros(0))
            .await?
            .id;
        let auth = handle.auth(server)?;
        register(&auth, "reset-user").await?;
        let token = fixture
            .server()
            .issue_password_reset("reset-user")
            .await
            .ok_or("reset capability missing")?;
        auth.password_reset(PasswordResetConsumeRequest {
            token: token.clone(),
            password: password(1),
        })
        .await?;
        let reused = auth
            .password_reset(PasswordResetConsumeRequest {
                token,
                password: password(2),
            })
            .await;
        assert!(matches!(
            reused,
            Err(ClientError::Api(papo_api::Error::Problem {
                status: 410,
                ..
            }))
        ));
        assert!(login(&auth, "reset-user").await.is_err());
        assert_eq!(auth.state(), AuthState::SignedOut);
        let session = auth
            .login(
                LoginRequest {
                    username: "reset-user".into(),
                    password: password(1),
                },
                UnixMicros(0),
            )
            .await?;
        online(&session).await?;
        assert_eq!(session.auth().state(), AuthState::Ready);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn device_revocation_is_account_scoped_and_refresh_reports_expired_credentials() -> Result {
    let fixture = Fixture::new(Config::default())?;
    fixture.run(async {
        let handle = fixture.client().handle();
        let server = handle
            .add_server(&fixture.server().base_url(), UnixMicros(0))
            .await?
            .id;
        let auth = handle.auth(server)?;
        register(&auth, "device-one").await?;
        register(&auth, "device-two").await?;
        let first = login(&auth, "device-one").await?;
        let second = login(&handle.auth(server)?, "device-two").await?;
        online(&first).await?;
        online(&second).await?;
        let first_auth = first.auth();
        let devices = first_auth.connected_devices().await?;
        assert_eq!(devices.value.connections.as_ref().map(Vec::len), Some(1));
        let other_devices = second.auth().connected_devices().await?;
        assert_eq!(
            other_devices.value.connections.as_ref().map(Vec::len),
            Some(1)
        );
        let dropped = first_auth
            .drop_connection(DropConnectionRequest {
                connection_id: "ALL".into(),
            })
            .await?;
        assert_eq!(dropped.value.dropped, Some(1));
        assert!(matches!(
            first_auth.refresh().await,
            Err(ClientError::Api(papo_api::Error::Problem {
                status: 401,
                ..
            }))
        ));
        assert_eq!(first_auth.state(), AuthState::Expired);
        assert!(!second.is_closed());
        assert!(second.auth().connected_devices().await.is_ok());
        // Signing in again through the refused account's own handle reaches the server.
        let again = login(&first_auth, "device-one").await?;
        online(&again).await?;
        assert_eq!(again.auth().state(), AuthState::Ready);
        again.auth().connected_devices().await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn failed_server_probe_is_not_committed_to_the_registry() -> Result {
    let fixture = Fixture::new(Config {
        rest: vec![RestStep {
            method: "GET".into(),
            path: "/server".into(),
            delay_ms: 0,
            failure: Some(Failure {
                status: 503,
                slug: "internal".into(),
            }),
        }],
        ..Config::default()
    })?;
    fixture.run(async {
        let handle = fixture.client().handle();
        assert!(matches!(
            handle
                .add_server(&fixture.server().base_url(), UnixMicros(0))
                .await,
            Err(ClientError::Api(papo_api::Error::Problem {
                status: 503,
                ..
            }))
        ));
        assert_eq!(handle.subscribe_registry().borrow().servers.len(), 0);
        assert!(
            handle
                .add_server(&fixture.server().base_url(), UnixMicros(0))
                .await
                .is_ok()
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn every_sign_in_saves_the_names_the_server_reports_now() -> Result {
    let fixture = Fixture::new(Config::default())?;
    fixture.run(async {
        let handle = fixture.client().handle();
        let server = handle
            .add_server(&fixture.server().base_url(), UnixMicros(0))
            .await?
            .id;
        let auth = handle.auth(server)?;
        register(&auth, "first-name").await?;
        let session = login(&auth, "first-name").await?;
        let account = session.account();
        let saved = |handle: &papo_sdk::ClientHandle| {
            handle
                .subscribe_registry()
                .borrow()
                .accounts
                .iter()
                .find(|saved| saved.id == account)
                .map(|saved| (saved.username.clone(), saved.display_name.clone()))
        };
        assert_eq!(
            saved(&handle),
            Some(("first-name".into(), Some("first-name".into())))
        );

        // The account is renamed and given a nickname on the server; the saved row is
        // not new, so only the second sign-in can bring the new names in.
        assert!(
            fixture
                .server()
                .rename_user("first-name", "second-name", Some("Second"))
                .await
        );
        let renamed = login(&handle.auth(server)?, "second-name").await?;
        assert_eq!(renamed.account(), account, "the same account");
        assert_eq!(
            saved(&handle),
            Some(("second-name".into(), Some("Second".into())))
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn the_backend_s_sign_in_rejections_are_classified_by_reason() -> Result {
    let fixture = Fixture::new(Config {
        public: false,
        server_password: Some(password(2)),
        ..Config::default()
    })?;
    fixture.run(async {
        let handle = fixture.client().handle();
        let server = handle
            .add_server(&fixture.server().base_url(), UnixMicros(0))
            .await?
            .id;
        let auth = handle.auth(server)?;
        let attempt = || {
            auth.register(RegisterRequest {
                username: "reason-user".into(),
                password: password(0),
            })
        };
        let locked = attempt().await.map(drop).unwrap_err();
        assert_eq!(
            AuthFailure::classify(&locked),
            Some(AuthFailure::ServerAccessRequired)
        );
        let wrong_server_password = auth
            .server_login(LoginServerRequest {
                server_password: password(3),
            })
            .await
            .unwrap_err();
        assert_eq!(
            AuthFailure::classify(&wrong_server_password),
            Some(AuthFailure::InvalidCredentials)
        );
        auth.server_login(LoginServerRequest {
            server_password: password(2),
        })
        .await?;
        attempt().await?;
        let taken = attempt().await.map(drop).unwrap_err();
        assert_eq!(
            AuthFailure::classify(&taken),
            Some(AuthFailure::UsernameTaken)
        );
        let wrong_password = auth
            .login(
                LoginRequest {
                    username: "reason-user".into(),
                    password: password(4),
                },
                UnixMicros(0),
            )
            .await
            .map(drop)
            .unwrap_err();
        assert_eq!(
            AuthFailure::classify(&wrong_password),
            Some(AuthFailure::InvalidCredentials)
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn abandoning_a_server_password_grant_preserves_the_existing_account() -> Result {
    let mut fixture = Fixture::new(Config {
        public: false,
        server_password: Some(password(2)),
        ..Config::default()
    })?;
    let account = fixture.run(async {
        let handle = fixture.client().handle();
        let id = handle
            .add_server(&fixture.server().base_url(), UnixMicros(0))
            .await?
            .id;
        let auth = handle.auth(id)?;
        let grant = || LoginServerRequest {
            server_password: password(2),
        };
        auth.server_login(grant()).await?;
        register(&auth, "kept-account").await?;
        let session = login(&auth, "kept-account").await?;
        online(&session).await?;
        let before = super::renewal::stored(&fixture, &session)?;
        session.auth().server_login(grant()).await?;
        assert_eq!(session.auth().state(), AuthState::Ready);
        let unchanged = super::renewal::stored(&fixture, &session)? == before;
        assert!(unchanged, "server login replaced the active credential");
        Ok::<_, Box<dyn std::error::Error>>(session.account())
    })??;
    fixture.reopen()?;
    fixture.run(async {
        online(&fixture.client().handle().session(account)?).await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
