//! Real account sessions and deterministic polling of the visibility receiver.
use super::{TimelineKey, watch};
use papo_sdk::secret::test_store::ScriptedSecretStore;
use papo_sdk::{
    AccountId, AuthService, Client, ClientConfig, ClientHandle, DataRoot, LoginRequest,
    RegisterRequest, Session, UnixMicros, Uuid,
};
use papo_test_server::{Config, TestServer};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Wake, Waker};

type Writes = BTreeMap<AccountId, Vec<Option<Uuid>>>;
thread_local! {
    static WRITES: RefCell<Option<Writes>> = const { RefCell::new(None) };
}

pub(super) fn record(account: AccountId, channel: Option<Uuid>) {
    WRITES.with_borrow_mut(|by_account| {
        if let Some(active) = by_account {
            active.entry(account).or_default().push(channel);
        }
    });
}

fn take_writes() -> Writes {
    WRITES.with_borrow_mut(|by_account| by_account.replace(BTreeMap::new()).unwrap_or_default())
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
            // A manually polled worker gets its own turn, independent of the driver's budget.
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

fn with_client<F: Future<Output = ()>>(run: impl FnOnce(ClientHandle, AuthService) -> F) {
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
    let id = runtime
        .block_on(handle.add_server(&server.base_url(), UnixMicros(0)))
        .unwrap()
        .id;
    let auth = handle.auth(id).unwrap();
    take_writes();
    runtime.block_on(run(handle, auth));
    WRITES.with_borrow_mut(Option::take);
    client.shutdown().unwrap();
    runtime.block_on(server.shutdown()).unwrap();
}

async fn login(auth: &AuthService, username: &str, register: bool) -> Session {
    let password = "Aqwertyuiopasdfgh!".to_owned();
    if register {
        auth.register(RegisterRequest {
            username: username.into(),
            password: password.clone(),
        })
        .await
        .unwrap();
    }
    auth.login(
        LoginRequest {
            username: username.into(),
            password,
        },
        UnixMicros(0),
    )
    .await
    .unwrap()
}

#[test]
fn focused_channel_reaches_its_newly_admitted_session_after_a_coalesced_replacement() {
    with_client(|handle, auth| async move {
        let first = login(&auth, "returning", true).await;
        let key = TimelineKey {
            account: first.account(),
            channel: Uuid::from_u128(77),
        };
        let (tx, rx) = watch::channel(Some(key));
        let mut route = Delivery::new(super::tell_seen(handle.clone(), rx));
        assert!(route.deliver());
        let selected = BTreeMap::from([(key.account, vec![Some(key.channel)])]);
        assert_eq!(take_writes(), selected);

        let other = login(&auth, "another", true).await;
        assert_ne!(other.account(), key.account);
        assert!(route.deliver());
        assert!(take_writes().is_empty());

        handle.remove_account(key.account).await.unwrap();
        let again = login(&auth, "returning", false).await;
        assert!(first.is_closed());
        assert_eq!(again.account(), key.account);
        assert!(route.deliver());
        assert_eq!(take_writes(), selected);
        tx.send_replace(None);
        assert!(route.deliver());
        assert_eq!(take_writes(), BTreeMap::from([(key.account, vec![None])]));
    });
}

#[test]
#[ignore = "24-account actual notification visibility delivery workload"]
fn account_visibility_delivery_workload() {
    with_client(|handle, auth| async move {
        let mut sessions = Vec::new();
        for count in 1..=24 {
            sessions.push(login(&auth, &format!("seen{count}"), true).await);
            if [1, 24].contains(&count) {
                exercise(handle.clone(), &sessions);
            }
        }
    });
}

fn exercise(handle: ClientHandle, sessions: &[Session]) {
    let (tx, rx) = watch::channel(None);
    let mut route = Delivery::new(super::tell_seen(handle, rx));
    assert!(route.deliver());
    assert!(take_writes().is_empty());
    let mut polls = 0;
    let mut last = None;
    let mut expected = Writes::new();
    for transition in 1..=300usize {
        let next = (transition % 3 != 0).then(|| TimelineKey {
            account: sessions[transition % sessions.len()].account(),
            channel: Uuid::from_u128(transition as u128),
        });
        if let Some(before) = last
            && next.is_none_or(|now| now.account != before)
        {
            expected.entry(before).or_default().push(None);
        }
        if let Some(now) = next {
            expected
                .entry(now.account)
                .or_default()
                .push(Some(now.channel));
        }
        last = next.map(|now| now.account);
        tx.send_replace(next);
        polls += usize::from(route.deliver());
    }
    let actual = take_writes();
    assert_eq!(actual, expected);
    let writes = actual.values().map(Vec::len).sum::<usize>();
    #[expect(clippy::print_stderr, reason = "manual component benchmark")]
    {
        eprintln!(
            "accounts={} transitions=300 workers=1 polls={polls} policy_writes={writes}",
            sessions.len()
        );
    }
}
