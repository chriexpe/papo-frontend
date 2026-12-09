//! Mutation uncertainty, bounded cleanup and foreign-wait cancellation without automatic replay.

use std::time::Duration;

use papo_sdk::{
    ApiError, ApiProblemKind, ClientError, CreateServerRequest, RegisterRequest, ServerSetupError,
    ServerSetupResult, SetupCredentialCleanup,
};

use super::{
    fixture::{Fixture, Result, password},
    provisioning::{credentials, fresh, nothing_persisted, prepared, request},
};

#[test]
fn an_empty_private_password_is_refused_by_the_backend_and_an_omitted_one_before_dispatch() -> Result
{
    let fixture = Fixture::new(fresh())?;
    fixture.run(async {
        let handle = fixture.client().handle();
        let setup = prepared(&fixture).await?;
        let refused = setup
            .provision(
                credentials(),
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
            "an explicitly empty private password must retain its typed refusal: {:?}",
            refused.result
        );
        assert_eq!(refused.credentials, SetupCredentialCleanup::Revoked);
        assert!(setup.is_consumed());
        assert_eq!(fixture.server().setup_request_counts().await.created, 0);

        let setup = handle
            .prepare_server_setup(&fixture.server().base_url())
            .await?;
        // An omitted visibility is private on the backend; without a password nobody could
        // ever sign in, so the SDK refuses before dispatch and the capability stays usable.
        for public in [None, Some(false)] {
            let refused = setup
                .provision(
                    credentials(),
                    CreateServerRequest {
                        public,
                        password: None,
                        ..request()
                    },
                )
                .await;
            assert!(
                matches!(refused, Err(ServerSetupError::PrivateWithoutPassword)),
                "a private setup without a password is refused before dispatch"
            );
            assert!(!setup.is_consumed());
        }
        let counts = fixture.server().setup_request_counts().await;
        assert_eq!(
            (counts.creations, counts.created, counts.logouts),
            (1, 0, 1)
        );
        nothing_persisted(&fixture);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn lost_registration_answer_is_uncertain_and_does_not_repeat_the_registration() -> Result {
    let fixture = Fixture::with_request_timeout(fresh(), Duration::from_secs(1))?;
    fixture.run(async {
        let setup = fixture
            .client()
            .handle()
            .prepare_server_setup(&fixture.server().base_url())
            .await?;
        let mut held = fixture
            .server()
            .hold_next_rest("POST", "/auth/register")
            .await?;
        let work = setup.clone();
        let registration = tokio::spawn(async move {
            work.register_owner(RegisterRequest {
                username: credentials().username,
                password: password(0),
            })
            .await
        });
        held.wait_started().await?;
        assert!(matches!(
            registration.await?,
            Err(ServerSetupError::RegistrationUnknown(ClientError::Timeout))
        ));
        assert!(!setup.is_consumed());
        held.release();
        assert_eq!(
            fixture.server().setup_request_counts().await.registrations,
            1
        );
        let outcome = setup.provision(credentials(), request()).await?;
        assert!(
            matches!(outcome.result, ServerSetupResult::Created(_)),
            "the user exists despite lost registration acknowledgment"
        );
        assert_eq!(outcome.credentials, SetupCredentialCleanup::Revoked);
        assert_eq!(
            fixture.server().setup_request_counts().await.registrations,
            1
        );
        nothing_persisted(&fixture);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn a_lost_creation_acknowledgment_is_unknown_even_when_discovery_now_succeeds() -> Result {
    let fixture = Fixture::with_request_timeout(fresh(), Duration::from_secs(1))?;
    fixture.run(async {
        let setup = prepared(&fixture).await?;
        let mut held = fixture.server().hold_next_rest("POST", "/server").await?;
        let work = setup.clone();
        let attempt = tokio::spawn(async move { work.provision(credentials(), request()).await });
        held.wait_started().await?;
        let outcome = attempt.await??;
        assert!(matches!(
            outcome.result,
            ServerSetupResult::Unknown(ClientError::Timeout)
        ));
        assert_eq!(outcome.credentials, SetupCredentialCleanup::Revoked);
        assert!(setup.is_consumed());
        held.release();
        assert!(matches!(
            fixture
                .client()
                .handle()
                .prepare_server_setup(&fixture.server().base_url())
                .await,
            Err(ServerSetupError::AlreadyConfigured)
        ));
        let counts = fixture.server().setup_request_counts().await;
        assert_eq!(
            (counts.creations, counts.created, counts.logouts),
            (1, 1, 1)
        );
        assert_eq!(fixture.server().active_sessions("setup-owner").await, 0);
        nothing_persisted(&fixture);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn cleanup_failure_keeps_acknowledged_creation_and_reports_unconfirmed_credentials() -> Result {
    let fixture = Fixture::new(fresh())?;
    fixture.run(async {
        let setup = prepared(&fixture).await?;
        fixture
            .server()
            .fail_next_rest("POST", "/auth/logout", 503)
            .await?;
        let outcome = setup.provision(credentials(), request()).await?;
        assert!(matches!(outcome.result, ServerSetupResult::Created(_)));
        assert_eq!(outcome.credentials, SetupCredentialCleanup::Unconfirmed);
        assert_eq!(fixture.server().active_sessions("setup-owner").await, 1);
        let counts = fixture.server().setup_request_counts().await;
        assert_eq!(
            (counts.creations, counts.created, counts.logouts),
            (1, 1, 1)
        );
        nothing_persisted(&fixture);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn cancelling_the_host_wait_leaves_one_bounded_creation_and_cleanup() -> Result {
    let fixture = Fixture::new(fresh())?;
    fixture.run(async {
        let setup = prepared(&fixture).await?;
        let mut created = fixture.server().hold_next_rest("POST", "/server").await?;
        let mut cleanup = fixture
            .server()
            .hold_next_rest("POST", "/auth/logout")
            .await?;
        let work = setup.clone();
        let waiting = tokio::spawn(async move { work.provision(credentials(), request()).await });
        created.wait_started().await?;
        waiting.abort();
        assert!(waiting.await.unwrap_err().is_cancelled());
        assert!(setup.is_consumed());
        created.release();
        cleanup.wait_started().await?;
        assert_eq!(fixture.server().active_sessions("setup-owner").await, 0);
        cleanup.release();
        let counts = fixture.server().setup_request_counts().await;
        assert_eq!(
            (counts.creations, counts.created, counts.logouts),
            (1, 1, 1)
        );
        assert!(matches!(
            setup.provision(credentials(), request()).await,
            Err(ServerSetupError::Consumed)
        ));
        nothing_persisted(&fixture);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
