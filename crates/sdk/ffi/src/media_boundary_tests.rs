//! Real-SDK ownership and cancellation regressions for the production media boundary.
use crate::{
    session::FfiSession,
    test_support::{Harness, TestResult},
};
use papo_sdk_ui::sdk;
use std::sync::Arc;

mod attachments;
mod calls;
mod composer;
mod source;

async fn operation_state(
    queue: &sdk::OutgoingService,
    id: sdk::Uuid,
    wanted: sdk::OperationState,
) -> TestResult<Arc<sdk::Operation>> {
    let mut changes = queue.subscribe().await?;
    loop {
        let value = changes
            .borrow_and_update()
            .operations
            .iter()
            .find(|value| value.id == id)
            .cloned();
        if let Some(value) = value {
            if value.state == wanted {
                return Ok(value);
            }
            if wanted == sdk::OperationState::Sent
                && matches!(
                    value.state,
                    sdk::OperationState::Failed | sdk::OperationState::Unknown
                )
            {
                return Err("outgoing failed instead of sending prepared bytes".into());
            }
        }
        changes.changed().await?;
    }
}

async fn text_channel(
    harness: &Harness,
    session: &FfiSession,
    name: &str,
) -> TestResult<(String, sdk::Uuid)> {
    let channel = harness
        .server()
        .create_channel(name)
        .await?
        .id
        .ok_or("channel")?;
    let id = channel.parse()?;
    let mut resources = session.inner.subscribe_resources();
    loop {
        if resources.borrow_and_update().channels.get(id).is_some() {
            return Ok((channel, id));
        }
        resources.changed().await?;
    }
}

// Draft replacement runs under the existing outgoing serial guard and completes collection.
async fn replace_draft_and_collect(session: &FfiSession, channel: sdk::Uuid) -> TestResult {
    session
        .inner
        .outgoing()
        .save_draft(channel, sdk::DraftBody::default(), sdk::UnixMicros(1), None)
        .await?;
    Ok(())
}
