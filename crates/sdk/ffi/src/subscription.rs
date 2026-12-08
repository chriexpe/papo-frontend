//! Cancellable pull delivery over SDK-owned bounded streams, without per-listener tasks or runtimes.
//!
//! A source is locked only for a synchronous poll. No pending foreign future owns its source:
//! `cancel` takes and drops it even when Kotlin never polls or drops that future again.

use crate::error::FfiError;
use futures_util::{Stream, future::poll_fn, stream};
use std::{
    pin::Pin,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

type Source<T> = Pin<Box<dyn Stream<Item = T> + Send>>;
pub(crate) struct PullStream<T> {
    stream: Mutex<Option<Source<T>>>,
    active: AtomicBool,
    cancel: CancellationToken,
}

struct Active<'a>(&'a AtomicBool);
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl<T> PullStream<T> {
    pub(crate) fn new(stream: impl Stream<Item = T> + Send + 'static) -> Self {
        Self {
            stream: Mutex::new(Some(Box::pin(stream))),
            active: AtomicBool::new(false),
            cancel: CancellationToken::new(),
        }
    }
    fn poll(&self, context: &mut Context<'_>) -> Poll<Option<T>> {
        let (result, retired) = {
            let mut guard = self
                .stream
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(source) = guard.as_mut() else {
                return Poll::Ready(None);
            };
            let result = source.as_mut().poll_next(context);
            let retired = if matches!(result, Poll::Ready(None)) {
                guard.take()
            } else {
                None
            };
            (result, retired)
        };
        drop(retired);
        result
    }
    pub(crate) async fn next(&self) -> Result<Option<T>, FfiError> {
        if self.cancel.is_cancelled() {
            return Ok(None);
        }
        self.active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| FfiError::Busy)?;
        let _active = Active(&self.active);
        Ok(tokio::select! {
            biased;
            ()=self.cancel.cancelled()=>None,
            item=poll_fn(|context|self.poll(context))=>item,
        })
    }
    pub(crate) fn close(&self) {
        self.cancel.cancel();
        let retired = self
            .stream
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(retired);
    }
}
impl<T> Drop for PullStream<T> {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Coalescing SDK state keeps its initial value, then waits for a changed image.
pub(crate) struct Watch<T> {
    source: PullStream<T>,
}
impl<T: Clone + Send + Sync + 'static> Watch<T> {
    pub(crate) fn new(receiver: watch::Receiver<T>) -> Self {
        let values = stream::unfold((receiver, true), |(mut receiver, initial)| async move {
            if !initial && receiver.changed().await.is_err() {
                return None;
            }
            let value = receiver.borrow_and_update().clone();
            Some((value, (receiver, false)))
        });
        Self {
            source: PullStream::new(values),
        }
    }
    pub(crate) async fn next(&self) -> Result<Option<T>, FfiError> {
        self.source.next().await
    }
    pub(crate) fn close(&self) {
        self.source.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        future::Future,
        sync::{Arc, atomic::AtomicUsize},
    };
    struct Pending(Arc<AtomicUsize>);
    impl Stream for Pending {
        type Item = ();
        fn poll_next(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<()>> {
            Poll::Pending
        }
    }
    impl Drop for Pending {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    fn poll_once<F: Future>(future: Pin<&mut F>) -> Poll<F::Output> {
        future.poll(&mut Context::from_waker(
            futures_util::task::noop_waker_ref(),
        ))
    }
    #[test]
    fn cancellation_drops_source_without_foreign_repoll_or_future_drop() {
        let drops = Arc::new(AtomicUsize::new(0));
        let observer = PullStream::new(Pending(Arc::clone(&drops)));
        let mut pending = std::pin::pin!(observer.next());
        assert!(poll_once(pending.as_mut()).is_pending());
        observer.close();
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        assert!(matches!(poll_once(pending.as_mut()), Poll::Ready(Ok(None))));
    }
    #[test]
    fn cancellation_drops_a_parked_watch_receiver_immediately() {
        let (sender, receiver) = watch::channel(1_u32);
        let observer = Watch::new(receiver);
        assert!(matches!(
            poll_once(std::pin::pin!(observer.next())),
            Poll::Ready(Ok(Some(1)))
        ));
        let mut pending = std::pin::pin!(observer.next());
        assert!(poll_once(pending.as_mut()).is_pending());
        observer.close();
        assert_eq!(sender.receiver_count(), 0);
    }
}
