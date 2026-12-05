//! Sending server settings' changes (`docs/design.md` §8): each change is one SDK call, and its
//! row waits while it runs; the SDK publishes the confirmed server, channels and roles, which the
//! page then shows (§8: no optimistic values). A failure keeps the old value with the row's
//! danger line and Try again, which sends the same change. One call at a time, as on the
//! account's pages; an answer lands only on the panel it was sent from, with the resources the
//! SDK published by then, so the page never shows the old ones after its row stops waiting.
//!
//! Owns the call and its answer; what a row sends is `server_settings_rows`' and
//! `server_settings_choices`'.

use std::sync::Arc;

use papo_sdk::ResourceSnapshot;
use papo_sdk::operations::administration::PatchServerRequest;
use papo_sdk::operations::channels::{
    ChangeChannelPositionRequest, CreateChannelRequest, UpdateChannelPermissionsRequest,
    UpdateChannelRequest,
};
use papo_sdk::operations::roles::{CreateRoleRequest, RoleGrants, RoleUpdate};

use super::Shell;
use super::settings_account::AccountCallError;
use papo_sdk::Uuid;
use papo_sdk::operations::OperationError;

use crate::settings::role_colour::stored_colour;
use crate::settings::rows::server::WebhookFacts;
use crate::settings::scope::{
    CategoryMove, EmojiTarget, NewChannelForm, NewChannelKind, RolesTarget, WebhookToken,
    WholeRole, grants_of,
};
use crate::settings::{PageId, RowId, ServerTarget, Target};

impl Shell {
    /// Sends `target` for `row`, which waits until the SDK answers.
    pub(super) fn server_send(&mut self, row: RowId, target: ServerTarget) {
        let (Some(sdk), Some(panel)) = (self.sdk.clone(), self.settings.as_mut()) else {
            return;
        };
        let Some(account) = panel.scope().server_account() else {
            return;
        };
        // One call at a time: the next waits for this one's answer.
        if panel.waiting.is_some() {
            return;
        }
        panel.asking = None;
        panel.waiting = Some(row);
        let serial = panel.serial();
        let updates = sdk.updates();
        let work = target.clone();
        sdk.run(move |client| async move {
            let done = send(&client, account, work).await;
            if let Err(error) = &done {
                log::warn!("a server setting was not saved: {error}");
            }
            let (resources, created) = match done {
                Ok(Sent { resources, created }) => (Some(resources), created),
                Err(_) => (None, None),
            };
            let answer = Answer {
                serial,
                row,
                target,
                resources,
                created,
            };
            updates.send_tx(move |shell, tx| {
                // What the change moved (a channel's row, a new row) slides into place.
                tx.animated();
                shell.server_answered(answer)
            });
        });
    }

    /// The SDK answered: the row stops waiting and shows its failure, or what the change leads
    /// to (the page shows the resources published by then; a new channel's form empties; a
    /// deleted channel's page goes; a change that signs everyone out closes the panel).
    fn server_answered(&mut self, answer: Answer) -> bool {
        let Answer {
            serial,
            row,
            target,
            resources,
            created,
        } = answer;
        let Some(account) = self
            .settings
            .as_ref()
            .filter(|panel| panel.serial() == serial)
            .and_then(|panel| panel.scope().server_account())
        else {
            return false;
        };
        let ok = resources.is_some();
        if let Some(resources) = resources {
            self.server_admin_resources(account, resources);
        }
        if ok && target.signs_everyone_out() {
            self.close_settings();
            return true;
        }
        let Some(panel) = self.settings.as_mut() else {
            return true;
        };
        panel.waiting = None;
        panel.saved(row, Target::Server(target.clone()), ok);
        // A colour changed on the disc while this call ran goes now.
        self.role_colour_answered(&target);
        if !ok {
            return true;
        }
        self.webhook_answered(&target, created);
        let Some(panel) = self.settings.as_mut() else {
            return true;
        };
        match target {
            ServerTarget::CreateChannel { kind: Some(_), .. } => {
                panel.new_channel = NewChannelForm::default();
                panel.go(PageId::ServerChannels);
            }
            ServerTarget::DeleteChannel(_) => panel.go(PageId::ServerChannels),
            ServerTarget::Roles(RolesTarget::Delete(_)) => panel.go(PageId::ServerRoles),
            ServerTarget::Emoji(EmojiTarget::Create { .. }) => {
                panel.emoji_draft = crate::settings::scope::EmojiDraft::default();
            }
            _ => {}
        }
        true
    }

    /// A failed answer as the SDK's would come: the headless tests.
    #[cfg(test)]
    pub(crate) fn server_failed_for_test(
        &mut self,
        serial: u64,
        row: RowId,
        target: ServerTarget,
    ) -> bool {
        self.server_answered(Answer {
            serial,
            row,
            target,
            resources: None,
            created: None,
        })
    }
}

/// An SDK call's answer, for the panel it was sent from.
struct Answer {
    serial: u64,
    row: RowId,
    target: ServerTarget,
    /// The account's resources once the call was confirmed; none when it failed.
    resources: Option<Arc<ResourceSnapshot>>,
    /// A webhook the call made, with its one-time token.
    created: Option<(WebhookFacts, WebhookToken)>,
}

/// What a confirmed call leaves: the account's resources by then, and a webhook it made.
struct Sent {
    resources: Arc<ResourceSnapshot>,
    created: Option<(WebhookFacts, WebhookToken)>,
}

/// Sends `target` as `account`; the account's resources as the SDK published them once the
/// call was confirmed (its refresh included).
#[expect(
    clippy::too_many_lines,
    reason = "one flat arm per server settings change, each a single SDK call"
)]
async fn send(
    client: &papo_sdk::ClientHandle,
    account: papo_sdk::AccountId,
    target: ServerTarget,
) -> Result<Sent, AccountCallError> {
    let session = client.session(account)?;
    let operations = session.operations();
    let mut created = None;
    match target {
        ServerTarget::Name(name) => {
            operations
                .patch_server(PatchServerRequest {
                    name: Some(name),
                    ..PatchServerRequest::default()
                })
                .await?;
        }
        ServerTarget::Image(picture) => {
            let (turns, crop) = (picture.edit.quarter_turns, picture.edit.crop);
            operations
                .update_server_image_from_image(&picture.staged, turns, crop)
                .await?;
        }
        ServerTarget::RemoveImage => {
            operations
                .patch_server(PatchServerRequest {
                    icon_blob: Some(String::new()),
                    icon_format: Some(String::new()),
                    ..PatchServerRequest::default()
                })
                .await?;
        }
        ServerTarget::Access { public, password } => {
            operations
                .patch_server(PatchServerRequest {
                    public: Some(public),
                    password: password.map(|password| password.0),
                    ..PatchServerRequest::default()
                })
                .await?;
        }
        ServerTarget::CreateChannel { name, kind, parent } => {
            let request = CreateChannelRequest {
                name,
                r#type: Some(kind.map_or("category", NewChannelKind::wire).to_owned()),
                parent_id: parent.map(|parent| parent.to_string()),
                ..CreateChannelRequest::default()
            };
            operations.create_channel(request).await?;
        }
        ServerTarget::UpdateChannel {
            channel,
            name,
            topic,
        } => {
            let request = UpdateChannelRequest { name, topic };
            operations.update_channel(channel, request).await?;
        }
        ServerTarget::MoveChannel {
            channel,
            from,
            to,
            category,
        } => {
            let request = ChangeChannelPositionRequest {
                old_position: from,
                new_position: to,
                // The backend's empty string takes it out of its category.
                parent_id: match category {
                    CategoryMove::Keep => None,
                    CategoryMove::Into(id) => Some(id.to_string()),
                    CategoryMove::Out => Some(String::new()),
                },
            };
            operations.move_channel(channel, request).await?;
        }
        ServerTarget::ChannelAccess {
            channel,
            role,
            access,
        } => {
            let mut request = UpdateChannelPermissionsRequest::default();
            request.permissions.read_channel = Some(access.read);
            request.permissions.send_messages = Some(access.send);
            request.permissions.delete_messages = Some(access.delete);
            request.permissions.connect_voice = Some(access.voice);
            operations
                .update_channel_permissions(channel, role, request)
                .await?;
        }
        ServerTarget::ChannelRoleRemoved { channel, role } => {
            operations.remove_channel_role(channel, role).await?;
        }
        ServerTarget::DeleteChannel(channel) => {
            operations.delete_channel(channel).await?;
        }
        ServerTarget::Roles(target) => send_roles(&session, target).await?,
        ServerTarget::Emoji(target) => {
            super::server_settings_emoji::send_emoji(&session, target).await?;
        }
        ServerTarget::Webhook(target) => {
            created = super::server_settings_webhooks::send_webhook(&session, target).await?;
        }
    }
    let resources = Arc::clone(&session.subscribe_resources().borrow());
    Ok(Sent { resources, created })
}

/// Sends a role's or a person's change (`send`'s rest). A role's change is made to the role
/// as the account's resources hold it now: the backend replaces a role whole.
async fn send_roles(
    session: &papo_sdk::Session,
    target: RolesTarget,
) -> Result<(), AccountCallError> {
    let operations = session.operations();
    match target {
        RolesTarget::Create(name) => {
            let request = CreateRoleRequest {
                name,
                color: None,
                permissions: Some(RoleGrants::default().into()),
                users: None,
            };
            operations.create_role(request).await?;
        }
        RolesTarget::Update { role, change } => {
            let whole = change.applied(role_now(session, role)?);
            let update = RoleUpdate {
                name: whole.name,
                color: whole.colour,
                permissions: whole.grants,
            };
            operations.update_role(role, update).await?;
        }
        RolesTarget::Delete(role) => {
            operations.delete_role(role).await?;
        }
        RolesTarget::Assign { role, user, on } => {
            if on {
                operations.assign_role(user, role).await?;
            } else {
                operations.remove_role(user, role).await?;
            }
        }
        RolesTarget::Ban { user, banned } => {
            operations.set_banned(user, banned).await?;
        }
    }
    Ok(())
}

/// Role `role` as the account's resources hold it now; an error when it is gone or its
/// permissions aren't all known.
fn role_now(session: &papo_sdk::Session, role: Uuid) -> Result<WholeRole, AccountCallError> {
    let resources = Arc::clone(&session.subscribe_resources().borrow());
    let record = resources
        .roles
        .get(role)
        .ok_or(OperationError::InvalidData)?;
    Ok(WholeRole {
        name: record.name.clone().unwrap_or_default(),
        colour: record.color.as_deref().and_then(stored_colour),
        grants: grants_of(&record.permissions).ok_or(OperationError::InvalidData)?,
    })
}
