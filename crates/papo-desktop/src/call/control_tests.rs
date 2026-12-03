//! Tests for `call/control.rs` against a real `papo_sdk::Client` (no network): Join answers
//! carry their join id through `Updates`, stale controls and videos for an inactive call are
//! fenced and dropped, and a `SharedScreen` for a call that is over is released immediately.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use papo_sdk::secret::test_store::ScriptedSecretStore;
use papo_sdk::{
    AccountId, CallAttemptId, CallError, CallSettings, Client, ClientConfig, DataRoot,
    ScreenSource, ServerAddress, Uuid, VideoKind,
};
use rune::{Cx, El, Env, Runtime, col};
use tokio::sync::mpsc;

use super::{Command, SharedScreen, run};
use crate::call::Control;
use crate::call_videos::VideoCommand;
use crate::sdk_bridge::{Callback, Post, Updates};

struct RecordScreen {
    released: Arc<AtomicBool>,
}

impl ScreenSource for RecordScreen {
    fn as_any(&self) -> &(dyn std::any::Any + Send + Sync) {
        self
    }
}

impl Drop for RecordScreen {
    fn drop(&mut self) {
        self.released.store(true, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct RecordedAnswers {
    answers: Vec<(u64, Result<CallAttemptId, CallError>)>,
}

struct Mailbox(std_mpsc::Sender<Callback<RecordedAnswers>>);

impl Post<RecordedAnswers> for Mailbox {
    fn post(&self, callback: Callback<RecordedAnswers>) {
        let _ = self.0.send(callback);
    }
}

fn empty_view(_: &RecordedAnswers, _: &mut Cx<RecordedAnswers>) -> El {
    col()
}

fn on_answered(
    state: &mut RecordedAnswers,
    join: u64,
    result: Result<CallAttemptId, CallError>,
) -> bool {
    state.answers.push((join, result));
    true
}

fn join_cmd(join: u64, account: AccountId, channel: u128) -> Command {
    Command::Join {
        join,
        account,
        channel: Uuid::from_u128(channel),
        settings: CallSettings::default(),
    }
}

#[test]
fn stale_controls_and_screens_are_fenced_and_join_errors_answer_in_order() {
    let profile = tempfile::tempdir().unwrap();
    let store = Arc::new(ScriptedSecretStore::default());
    let mut client = Client::open(
        DataRoot::new(profile.path()),
        store,
        ClientConfig::default(),
    )
    .unwrap();
    let handle = client.handle();

    let (post_tx, post_rx) = std_mpsc::channel();
    let post: Arc<dyn Post<RecordedAnswers>> = Arc::new(Mailbox(post_tx));
    let updates = Updates::for_test(post);
    let (tx, rx) = mpsc::unbounded_channel();

    let server = ServerAddress::parse("https://talk.example").unwrap().id();
    let account = AccountId::new(server, Uuid::from_u128(1));
    let attempt = CallAttemptId::from_raw(9);
    let released = Arc::new(AtomicBool::new(false));
    let screen = SharedScreen(Arc::new(RecordScreen {
        released: Arc::clone(&released),
    }));

    // Stale control, video, and share for a call that isn't active: fenced cleanly and screen
    // source released.
    for command in [
        Command::Control {
            account,
            attempt,
            control: Control::Mute(true),
        },
        Command::Video {
            account,
            attempt,
            video: VideoCommand::Unbind {
                participant: Uuid::from_u128(2),
                kind: VideoKind::Camera,
            },
        },
        Command::Share {
            account,
            attempt,
            screen: Some(screen),
        },
        // Join on an unknown account answers with an error; cancelling an unrelated join is a no-op.
        join_cmd(42, account, 100),
        Command::CancelJoin { join: 99 },
    ] {
        tx.send(command).unwrap();
    }

    let callbacks = client
        .block_on(async {
            let task = tokio::spawn(run(handle, updates, rx, on_answered));
            let recv_next = || async {
                tokio::time::timeout(Duration::from_secs(5), async {
                    loop {
                        if let Ok(callback) = post_rx.try_recv() {
                            return callback;
                        }
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                })
                .await
                .expect("join callback posted")
            };
            // Wait for join 42 before sending join 43 (a concurrent Join replaces a pending one),
            // and wait for join 43 before dropping `tx` so `commands.recv() => None` never races.
            let first = recv_next().await;
            tx.send(join_cmd(43, account, 101)).unwrap();
            let second = recv_next().await;
            drop(tx);
            tokio::time::timeout(Duration::from_secs(5), task)
                .await
                .expect("control task exited")
                .unwrap();
            [first, second]
        })
        .unwrap();

    let mut rt = Runtime::with_text(
        RecordedAnswers::default(),
        empty_view,
        (200.0, 200.0),
        Env::default(),
        crate::fonts::text_system(),
    );
    for callback in callbacks {
        rt.update_if(callback);
    }
    assert!(released.load(Ordering::SeqCst), "stale screen released");
    assert_eq!(rt.state.answers.len(), 2);
    assert_eq!(rt.state.answers[0].0, 42);
    assert!(rt.state.answers[0].1.is_err());
    assert_eq!(rt.state.answers[1].0, 43);
    assert!(rt.state.answers[1].1.is_err());
    let _ = client.shutdown();
}
