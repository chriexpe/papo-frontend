//! Session-bound SDK composer handles for the desktop's open editors and their bridge effects.

use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use papo_sdk::{
    ComposerDraft, DraftBody, OperationKind, OutgoingError, OutgoingMessage, Session, UnixMicros,
    Uuid,
};

use super::Shell;
use crate::sdk_bridge::Sdk;
use crate::timeline::TimelineKey;

/// The SDK writer for each open editor. Its clones share the editor's write order.
#[derive(Clone, Default)]
pub(crate) struct DraftWrites(Arc<StdMutex<HashMap<TimelineKey, ComposerDraft>>>);

impl DraftWrites {
    pub(super) fn writer(&self, key: TimelineKey, session: &Session) -> ComposerDraft {
        let mut writers = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if session.is_closed() {
            return session.outgoing().composer(key.channel);
        }
        let writer = writers
            .entry(key)
            .or_insert_with(|| session.outgoing().composer(key.channel));
        if writer.is_closed() {
            *writer = session.outgoing().composer(key.channel);
        }
        writer.clone()
    }

    /// Forgets the writers of accounts no longer saved.
    pub(super) fn retain_accounts(&self, keep: impl Fn(papo_sdk::AccountId) -> bool) {
        let mut writers = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        writers.retain(|key, writer| keep(key.account) && !writer.is_closed());
    }
}

/// Persists one autosave on the SDK writer and reports a rejected save to the editor.
pub(super) fn save_effect(
    sdk: &Sdk<Shell>,
    writes: &DraftWrites,
    key: TimelineKey,
    draft: DraftBody,
    seq: u64,
) {
    let writes = writes.clone();
    let updates = sdk.updates();
    sdk.finish(move |client| async move {
        let saved = match client.session(key.account) {
            Ok(session) => writes.writer(key, &session).save(seq, draft, now()).await,
            Err(error) => Err(error.into()),
        };
        if let Err(error) = saved {
            log::warn!("a draft was not saved: {error}");
            updates.send(move |shell| shell.composer.save_failed(key, seq));
        }
    });
}

/// Queues `message` with identity `local`. "Mention when replying" is not
/// sent: the backend does not store it yet (the switch is a mock).
pub(super) async fn queue_message(
    session: &Session,
    channel: Uuid,
    local: Uuid,
    message: OutgoingMessage,
) -> Result<(), OutgoingError> {
    session
        .outgoing()
        .enqueue(channel, local, OperationKind::Message(message), now())
        .await
}

/// The wall clock, as the SDK stamps drafts and intents (never to order
/// them).
pub(super) fn now() -> UnixMicros {
    let micros = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_micros()).unwrap_or(i64::MAX)
        });
    UnixMicros(micros)
}
