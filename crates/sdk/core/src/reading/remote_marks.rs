//! Resolve server marks that local evidence could not order. The socket generation owns
//! these requests; the reading writer only admits results for the same mark and incarnation.

use std::{collections::BTreeMap, sync::Arc};

use futures_util::{StreamExt, TryStreamExt, stream};

use super::reconcile_marks::{self, MarkScope};
use crate::{
    ClientError, Generation, ServerReadPoint, Session, read_points::UploadedPoint,
    reconcile::ResourceConnection, session::SessionInner,
};

pub(crate) async fn run(
    inner: &Arc<SessionInner>,
    connection: &ResourceConnection,
    generation: Generation,
) -> Result<(), ClientError> {
    let session = connection.client.session(inner.account)?;
    if !Arc::ptr_eq(&session.inner, inner) {
        return Err(ClientError::Superseded);
    }
    let mut updates = session.subscribe_reading();
    let mut attempted = BTreeMap::new();
    let mut initial = true;
    loop {
        updates.borrow_and_update();
        let work: Vec<_> = {
            let pending = inner.reading.unresolved.lock().await;
            attempted.retain(|id, _| pending.contains_key(id));
            // Capture the mark and its incarnation together, before queuing the read.
            inner.epochs.apply(generation, || {
                pending
                    .iter()
                    .filter_map(|(&channel, mark)| {
                        let scope = MarkScope {
                            channel,
                            generation,
                            incarnation: inner.reading.positions.revocation_epoch(channel),
                        };
                        if scope.check(&session).is_err()
                            || attempted.get(&channel).is_some_and(|(prior, epoch)| {
                                prior == mark && *epoch == scope.incarnation
                            })
                        {
                            return None;
                        }
                        Some((scope, mark.clone()))
                    })
                    .collect()
            })?
        };
        let mut results = stream::iter(work)
            .map(async |(scope, mark)| {
                let completed = resolve(&session, connection, scope, &mark).await?;
                Ok::<_, ClientError>((scope, mark, completed))
            })
            .buffer_unordered(4);
        while let Some((scope, mark, completed)) = results.try_next().await? {
            if completed {
                attempted.insert(scope.channel, (mark, scope.incarnation));
            }
        }
        if initial {
            inner
                .history
                .counters
                .catchup_generation
                .fetch_max(generation.get(), std::sync::atomic::Ordering::Release);
            initial = false;
        }
        updates.changed().await.map_err(|_| ClientError::Closed)?;
    }
}

async fn resolve(
    session: &Session,
    connection: &ResourceConnection,
    scope: MarkScope,
    server: &ServerReadPoint,
) -> Result<bool, ClientError> {
    let MarkScope {
        channel,
        generation,
        incarnation,
    } = scope;
    let reading = &session.inner.reading;
    if scope.check(session).is_err() {
        return Ok(false);
    }
    let Some(state) = session.reading_state(channel) else {
        return Ok(false);
    };
    let head = reading.heads.lock().await.get(&channel).copied();
    let result = reconcile_marks::resolve(session, connection, scope, server, &state, head).await;
    let _serial = reading.serial.lock().await;
    session.inner.epochs.validate(generation)?;
    let mut unresolved = reading.unresolved.lock().await;
    if unresolved.get(&channel) != Some(server) || scope.check(session).is_err() {
        return Ok(false);
    }
    let point = match result {
        // An interrupted request is eligible again when the reading image changes.
        Err(ClientError::Superseded) => return Ok(false),
        Ok(None) => return Ok(true),
        Ok(Some(point)) => point,
        Err(error) => return Err(error),
    };
    let mut image = (**reading.image.borrow()).clone();
    let Some(state) = image.channels.get_mut(&channel) else {
        return Ok(false);
    };
    state.uploaded_point = state.uploaded_point.max(Some(point));
    let saved = UploadedPoint {
        server: server.clone(),
        created_at_us: Some(point.created_at_us),
        known_point: state.uploaded_point,
    };
    if session
        .client
        .inner
        .registry
        .save_uploaded_read_at(
            Arc::clone(&session.inner),
            channel,
            generation,
            saved,
            incarnation,
        )
        .await?
    {
        session.inner.epochs.apply(generation, || {
            unresolved.remove(&channel);
        })?;
        drop(unresolved);
        reading.publish(&session.inner, image).await?;
        return Ok(true);
    }
    Ok(false)
}
