//! Fetches the admitted facts implied by a journaled event; the pump owns cancellation and ordering.

use crate::session::SessionInner;
use crate::{
    CacheResource,
    reconcile::ResourceConnection,
    reconcile_fetch,
    resource_admission::Admission,
    resource_commit::{FetchResult, Observation},
    resources::AdmittedMutation,
};
use papo_api::gateway::{Event, KnownEvent, PresenceUpdateEvent};

/// Whether `event` implies resource facts to admit. A presence update does when its nickname
/// differs from the one `session` holds for a person it knows: the backend sends the stored
/// nickname with every presence update, most of which change nothing.
pub(crate) fn relevant(session: &SessionInner, event: &Event) -> bool {
    if let Event::Known(KnownEvent::PresenceUpdate(update)) = event {
        return changes_nickname(session, update);
    }
    matches!(
        event,
        Event::Known(
            KnownEvent::ChannelCreate(_)
                | KnownEvent::ChannelUpdate(_)
                | KnownEvent::ChannelDelete(_)
                | KnownEvent::UserJoin(_)
                | KnownEvent::RoleAdd(_)
                | KnownEvent::RoleRemove(_)
                | KnownEvent::AvatarUpdate(_)
                | KnownEvent::DMUpdate(_)
        )
    )
}

pub(crate) async fn fetch(
    admission: Admission<'_>,
    connection: &ResourceConnection,
    observation: &mut Observation<'_>,
    event: &Event,
) -> FetchResult {
    let mut mutation = AdmittedMutation::default();
    let Event::Known(event) = event else {
        return Ok(mutation);
    };
    match event {
        KnownEvent::ChannelCreate(_)
        | KnownEvent::ChannelUpdate(_)
        | KnownEvent::ChannelDelete(_) => {
            reconcile_fetch::channels(connection, admission, &mut mutation).await?;
        }
        KnownEvent::UserJoin(event) => {
            let user = admission.event_user(&event.user_id)?;
            reconcile_fetch::summaries(connection, admission, &[user], &mut mutation).await?;
        }
        KnownEvent::RoleAdd(event) => {
            let user = admission.event_user(&event.user_id)?;
            reconcile_fetch::summaries(connection, admission, &[user], &mut mutation).await?;
            observation
                .before_rest(CacheResource::Members, &mutation)
                .await?;
            reconcile_fetch::role_change(connection, admission, observation, &mut mutation).await?;
        }
        KnownEvent::RoleRemove(event) => {
            let user = admission.event_user(&event.user_id)?;
            reconcile_fetch::summaries(connection, admission, &[user], &mut mutation).await?;
            observation
                .before_rest(CacheResource::Members, &mutation)
                .await?;
            reconcile_fetch::role_change(connection, admission, observation, &mut mutation).await?;
        }
        KnownEvent::AvatarUpdate(event) => {
            let user = admission.event_user(&event.user_id)?;
            if connection
                .client
                .inner
                .media
                .invalidate_avatar(connection.cache.account_id(), user)
                .await
                .is_err()
            {
                connection
                    .client
                    .inner
                    .disk_status
                    .send_replace(crate::DiskStatus::Fault(crate::DiskFault::Media));
            }
            reconcile_fetch::summaries(connection, admission, &[user], &mut mutation).await?;
            mutation.invalidate_profiles.push(user);
        }
        KnownEvent::DMUpdate(_) => {
            reconcile_fetch::social(connection, admission, observation, &mut mutation).await?;
        }
        // The event states the nickname itself: nothing to fetch.
        KnownEvent::PresenceUpdate(update) => {
            let user = admission.event_user(&update.user_id)?;
            if let Some(nickname) = update.nickname.clone() {
                mutation
                    .summaries
                    .push(admission.presence_nickname(user, nickname)?);
            }
        }
        _ => {}
    }
    Ok(mutation)
}

/// Whether `update` states a nickname other than the one held for a person `session` knows.
fn changes_nickname(session: &SessionInner, update: &PresenceUpdateEvent) -> bool {
    let (Some(nickname), Ok(user)) = (update.nickname.as_deref(), update.user_id.parse()) else {
        return false;
    };
    let resources = session.resources.borrow();
    let Some(held) = resources.users.get(user) else {
        return false;
    };
    let stated = crate::nickname::is_stated(nickname).then_some(nickname);
    held.nickname.as_deref() != stated
}
