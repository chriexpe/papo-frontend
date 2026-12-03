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

use super::Shell;
use super::settings_account::AccountCallError;
use crate::settings::scope::{CategoryMove, NewChannelForm, NewChannelKind};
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
            let answer = Answer {
                serial,
                row,
                target,
                resources: done.ok(),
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
        if !ok {
            return true;
        }
        match target {
            ServerTarget::CreateChannel { kind: Some(_), .. } => {
                panel.new_channel = NewChannelForm::default();
                panel.go(PageId::ServerChannels);
            }
            ServerTarget::DeleteChannel(_) => panel.go(PageId::ServerChannels),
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
}

/// Sends `target` as `account`; the account's resources as the SDK published them once the
/// call was confirmed (its refresh included).
async fn send(
    client: &papo_sdk::ClientHandle,
    account: papo_sdk::AccountId,
    target: ServerTarget,
) -> Result<Arc<ResourceSnapshot>, AccountCallError> {
    let session = client.session(account)?;
    let operations = session.operations();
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
    }
    let published = Arc::clone(&session.subscribe_resources().borrow());
    Ok(published)
}
