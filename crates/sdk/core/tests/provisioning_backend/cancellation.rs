//! A response from the actual pinned handler can be lost independently of backend validation.

use std::{
    future::Future,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread,
    time::{Duration, Instant},
};

use papo_sdk::{
    Client, ClientConfig, ClientError, CreateServerRequest, DataRoot, LoginRequest,
    RegisterRequest, ServerSetupResult, SetupCredentialCleanup,
    secret::test_store::{Operation, ScriptedSecretStore},
};

use super::Result;

#[derive(serde::Deserialize)]
struct HeldResponse {
    status: u16,
    requests: u64,
}

pub(super) fn prove(address: &str, password: &str) -> Result {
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
    let setup = client.block_on(prepare(&client, address, password))??;
    let held = setup.clone();
    let password = password.to_owned();
    let caller = thread::spawn(move || {
        host_wait(held.provision(
            LoginRequest {
                username: "cancelproof".into(),
                password,
            },
            // The unchanged pinned handler rejects this. Withholding that real response means
            // the SDK cannot know the refusal and must still classify creation as uncertain.
            CreateServerRequest {
                name: String::new(),
                public: Some(true),
                ..Default::default()
            },
        ))
    });
    let observed = client.block_on(observe(address))??;
    assert_eq!((observed.status, observed.requests), (400, 1));
    assert!(setup.is_consumed());
    let registry = client.handle().subscribe_registry();
    assert_eq!(registry.borrow().servers, [] as [papo_sdk::SavedServer; 0]);
    assert_eq!(
        registry.borrow().accounts,
        [] as [papo_sdk::SavedAccount; 0]
    );
    assert_eq!(store.calls(Operation::Write), 0);
    let report = client.shutdown()?;
    assert!(report.reads_drained && report.state.finished && report.shared.finished);
    let outcome = caller
        .join()
        .map_err(|_| "pinned setup caller panicked")??;
    assert!(matches!(
        outcome.result,
        ServerSetupResult::Unknown(ClientError::Closed)
    ));
    assert_eq!(outcome.credentials, SetupCredentialCleanup::Unconfirmed);
    // Client cancellation closes the held request. The proof-only barrier is also bounded;
    // no endpoint, account readiness or durable credential was added to production.
    Ok(())
}

async fn prepare(client: &Client, address: &str, password: &str) -> Result<papo_sdk::ServerSetup> {
    let setup = client.handle().prepare_server_setup(address).await?;
    setup
        .register_owner(RegisterRequest {
            username: "cancelproof".into(),
            password: password.into(),
        })
        .await?;
    let armed = reqwest::Client::new()
        .post(format!("{address}/__proof/setup-hold"))
        .send()
        .await
        .map_err(|_| "pinned setup barrier admission failed")?;
    assert_eq!(armed.status(), 204);
    Ok(setup)
}

async fn observe(address: &str) -> Result<HeldResponse> {
    let observed = tokio::time::timeout(Duration::from_secs(10), async {
        reqwest::Client::new()
            .get(format!("{address}/__proof/setup-hold"))
            .send()
            .await?
            .error_for_status()?
            .json::<HeldResponse>()
            .await
    })
    .await?
    .map_err(|_| "pinned setup response barrier failed")?;
    Ok(observed)
}

pub(super) async fn release(address: &str) -> Result {
    reqwest::Client::new()
        .post(format!("{address}/__proof/setup-release"))
        .send()
        .await
        .map_err(|_| "pinned setup barrier release failed")?
        .error_for_status()
        .map_err(|_| "pinned setup barrier release refused")?;
    Ok(())
}

fn host_wait<F: Future>(future: F) -> F::Output {
    struct HostWake(thread::Thread);
    impl Wake for HostWake {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(HostWake(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => {
                assert!(
                    Instant::now() < deadline,
                    "pinned setup foreign wait exceeded watchdog"
                );
                thread::park_timeout(deadline.saturating_duration_since(Instant::now()));
            }
        }
    }
}
