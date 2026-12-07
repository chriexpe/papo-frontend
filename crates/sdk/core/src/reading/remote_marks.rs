//! Resolve server marks that local evidence could not order. The socket generation owns
//! these requests; the reading writer only admits results for the same mark and incarnation.

use std::{collections::BTreeMap, sync::Arc};

use futures_util::{StreamExt, TryStreamExt, stream};

use super::reconcile_marks;
use crate::{
    ClientError, Generation, ServerReadPoint, Session, Uuid, read_points::UploadedPoint,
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
        let pending = inner.reading.unresolved.lock().await.clone();
        attempted.retain(|id, _| pending.contains_key(id));
        let work = pending.into_iter().filter_map(|(id, mark)| {
            let incarnation = inner.reading.positions.revocation_epoch(id);
            let entry = (mark.clone(), incarnation);
            if attempted.get(&id) == Some(&entry) {
                return None;
            }
            attempted.insert(id, entry);
            Some((id, mark, incarnation))
        });
        stream::iter(work)
            .map(async |(channel, mark, incarnation)| {
                resolve(&session, connection, generation, channel, mark, incarnation).await
            })
            .buffer_unordered(4)
            .try_collect::<()>()
            .await?;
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
    generation: Generation,
    channel: Uuid,
    server: ServerReadPoint,
    incarnation: u64,
) -> Result<(), ClientError> {
    let reading = &session.inner.reading;
    if reading
        .positions
        .check_writable(channel, generation, incarnation)
        .is_some()
    {
        return Ok(());
    }
    let Some(state) = session.reading_state(channel) else {
        return Ok(());
    };
    let head = reading.heads.lock().await.get(&channel).copied();
    let result = reconcile_marks::resolve(
        session, connection, generation, channel, &server, &state, head,
    )
    .await;
    let _serial = reading.serial.lock().await;
    session.inner.epochs.validate(generation)?;
    let mut unresolved = reading.unresolved.lock().await;
    if unresolved.get(&channel) != Some(&server)
        || reading
            .positions
            .check_writable(channel, generation, incarnation)
            .is_some()
    {
        return Ok(());
    }
    let Some(point) = result? else {
        return Ok(());
    };
    let mut image = (**reading.image.borrow()).clone();
    let Some(state) = image.channels.get_mut(&channel) else {
        return Ok(());
    };
    state.uploaded_point = state.uploaded_point.max(Some(point));
    let saved = UploadedPoint {
        server,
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
    }
    Ok(())
}
