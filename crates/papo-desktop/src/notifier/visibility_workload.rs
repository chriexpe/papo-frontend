//! Matched actual receiver poll and policy-write counts, independent of scheduler coalescing.
use super::{TimelineKey, watch};
use papo_sdk::secret::test_store::ScriptedSecretStore;
use papo_sdk::{Client, ClientConfig, DataRoot, LoginRequest, RegisterRequest, UnixMicros, Uuid};
use papo_test_server::{Config, TestServer};
use std::cell::Cell;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Wake, Waker};

thread_local! {
    pub(super) static WRITES: Cell<usize> = const { Cell::new(0) };
}

struct Ready(AtomicBool);
impl Wake for Ready {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.0.store(true, Ordering::Relaxed);
    }
}

struct Delivery<'a> {
    task: Pin<Box<dyn Future<Output = ()> + 'a>>,
    ready: Arc<Ready>,
}
impl<'a> Delivery<'a> {
    fn new(task: impl Future<Output = ()> + 'a) -> Self {
        Self {
            // Each worker has its own scheduler turn in production. A manual poll must
            // not consume the cooperative budget of this single test driver instead.
            task: Box::pin(tokio::task::unconstrained(task)),
            ready: Arc::new(Ready(AtomicBool::new(true))),
        }
    }
    fn deliver(&mut self) -> bool {
        if !self.ready.0.swap(false, Ordering::Relaxed) {
            return false;
        }
        let waker = Waker::from(self.ready.clone());
        assert!(
            self.task
                .as_mut()
                .poll(&mut Context::from_waker(&waker))
                .is_pending()
        );
        true
    }
}

#[test]
#[ignore = "24-account actual notification visibility delivery workload"]
fn account_visibility_delivery_workload() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let server = runtime
        .block_on(TestServer::start(Config::default()))
        .unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut client = Client::open(
        DataRoot::new(root.path()),
        Arc::new(ScriptedSecretStore::default()),
        ClientConfig {
            insecure_loopback: true,
            ..Default::default()
        },
    )
    .unwrap();
    let handle = client.handle();
    runtime.block_on(async {
        let id = handle.add_server(&server.base_url(), UnixMicros(0)).await.unwrap().id;
        let auth = handle.auth(id).unwrap();
        let mut sessions = Vec::new();
        for count in 1..=24 {
            let username = format!("seen{count}");
            let password = "Aqwertyuiopasdfgh!".to_owned();
            auth.register(RegisterRequest { username: username.clone(), password: password.clone() }).await.unwrap();
            sessions.push(auth.login(LoginRequest { username, password }, UnixMicros(0)).await.unwrap());
            if ![1,24].contains(&count) { continue; }
            let (tx, rx) = watch::channel(None);
            let mut tasks: Vec<_> = sessions.iter().map(|session| Delivery::new(super::tell_session(session.clone(), rx.clone()))).collect();
            let worker_count = tasks.len();
            for task in &mut tasks { assert!(task.deliver()); }
            WRITES.set(0);
            let mut polls = 0;
            let mut last = None;
            let mut expected_writes = 0;
            for transition in 1..=300usize {
                let next = (transition % 3 != 0).then(|| TimelineKey {
                    account: sessions[transition % count].account(),
                    channel: Uuid::from_u128(transition as u128),
                });
                expected_writes += usize::from(next.is_some());
                expected_writes += usize::from(last.is_some_and(|before| next.is_none_or(|now| now.account != before)));
                last = next.map(|now| now.account);
                tx.send_replace(next);
                for task in &mut tasks { polls += usize::from(task.deliver()); }
            }
            let writes = WRITES.get();
            assert_eq!(writes, expected_writes);
            #[expect(clippy::print_stderr, reason = "manual component benchmark")]
            { eprintln!("accounts={count} transitions=300 workers={worker_count} polls={polls} policy_writes={writes}"); }
        }
    });
    client.shutdown().unwrap();
    runtime.block_on(server.shutdown()).unwrap();
}
