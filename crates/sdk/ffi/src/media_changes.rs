//! Typed, bounded media invalidations. Lag asks the consumer to reread its visible references.
use crate::{
    error::FfiError, media_source::FfiMediaSource, session::FfiSession, subscription::PullStream,
};
use std::sync::Arc;

/// Invalidation only; fetching still goes through the captured session's authority.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiMediaChange {
    /// One mutable media representation was refreshed or invalidated.
    Source {
        /// The exact account-authorized representation whose cached image may have changed.
        source: FfiMediaSource,
    },
    /// Re-read visible references after initial subscription or observer lag.
    Reset,
}
#[derive(uniffi::Object)]
/// Bounded invalidation observer that never grants media access or retains a download.
pub struct FfiMediaChanges {
    stream: PullStream<FfiMediaChange>,
}
#[uniffi::export]
impl FfiMediaChanges {
    /// Return one invalidation or reset; an absent result means the observer is closed.
    ///
    /// # Errors
    /// Returns busy if another pull is pending; cancellation ends the observer promptly.
    pub async fn next(&self) -> Result<Option<FfiMediaChange>, FfiError> {
        self.stream.next().await
    }
    /// Release the SDK invalidation observer and wake a pending pull.
    pub fn cancel(&self) {
        self.stream.close();
    }
}
#[uniffi::export]
impl FfiSession {
    /// Installs the bounded SDK observer before returning its initial reset.
    ///
    /// # Errors
    /// Returns closed when this exact session has been retired.
    pub fn subscribe_media_changes(&self) -> Result<Arc<FfiMediaChanges>, FfiError> {
        self.ensure_open()?;
        let changes = self.inner.media().changed_sources();
        let resources = self.inner.subscribe_resources();
        let stream = futures_util::stream::unfold(
            (changes, resources, true),
            |(mut changes, mut resources, initial)| async move {
                if initial {
                    return Some((FfiMediaChange::Reset, (changes, resources, false)));
                }
                loop {
                    tokio::select! { biased;
                        ended=resources.changed()=>if ended.is_err() { return None; },
                        next=changes.recv()=>{
                            let event=match next {
                                Ok(source)=>FfiMediaChange::Source { source:source.into() },
                                Err(tokio::sync::broadcast::error::RecvError::Lagged(_))=>FfiMediaChange::Reset,
                                Err(tokio::sync::broadcast::error::RecvError::Closed)=>return None,
                            };
                            return Some((event,(changes,resources,false)));
                        }
                    }
                }
            },
        );
        Ok(Arc::new(FfiMediaChanges {
            stream: PullStream::new(stream),
        }))
    }
}
