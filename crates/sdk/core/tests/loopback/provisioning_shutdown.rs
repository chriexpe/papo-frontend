//! A foreign caller observes original mutation certainty when client shutdown interrupts cleanup.

use std::{
    future::Future,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread,
    time::{Duration, Instant},
};

use papo_sdk::{ClientError, ServerSetupResult, SetupCredentialCleanup};

use super::{
    fixture::{Fixture, Result},
    provisioning::{credentials, fresh, nothing_persisted, prepared, request},
};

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
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => {
                assert!(
                    Instant::now() < deadline,
                    "foreign setup wait exceeded watchdog"
                );
                thread::park_timeout(deadline.saturating_duration_since(Instant::now()));
            }
        }
    }
}

#[test]
fn shutdown_preserves_known_creation_but_never_invents_a_lost_acknowledgment() -> Result {
    for after_ack in [false, true] {
        let mut fixture = Fixture::new(fresh())?;
        let (held, caller) = fixture.run(async {
            let setup = prepared(&fixture).await?;
            let path = if after_ack { "/auth/logout" } else { "/server" };
            let mut held = fixture.server().hold_next_rest("POST", path).await?;
            let caller = thread::spawn(move || {
                assert!(tokio::runtime::Handle::try_current().is_err());
                host_wait(setup.provision(credentials(), request()))
            });
            held.wait_started().await?;
            nothing_persisted(&fixture);
            let counts = fixture.server().setup_request_counts().await;
            assert_eq!((counts.creations, counts.created), (1, 1));
            Ok::<_, Box<dyn std::error::Error>>((held, caller))
        })??;
        fixture.close_client()?;
        let outcome = caller
            .join()
            .map_err(|_| "foreign setup caller panicked")??;
        assert_eq!(outcome.credentials, SetupCredentialCleanup::Unconfirmed);
        if after_ack {
            assert!(matches!(outcome.result, ServerSetupResult::Created(_)));
        } else {
            assert!(matches!(
                outcome.result,
                ServerSetupResult::Unknown(ClientError::Closed)
            ));
        }
        held.release();
        fixture.finish()?;
    }
    Ok(())
}
