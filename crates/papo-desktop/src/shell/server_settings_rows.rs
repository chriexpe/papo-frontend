//! What server settings' rows do (`docs/design.md` §8): a channel's access switch, the action
//! and destructive rows, ↑ ↓ on a channel, and text rows (their value for the field, and Save).
//!
//! Owns the transitions; sending is `server_settings_send`'s, the rows `settings::rows::server*`'.

use rune::{TextEdit, Tx};

use super::Shell;
use crate::settings::role_colour::typed_colour;
use crate::settings::rows::server::SERVER_NAME_MOST;
use crate::settings::rows::server_channels::{CHANNEL_NAME_MOST, CHANNEL_TOPIC_MOST, siblings};
use crate::settings::rows::server_roles::{COLOUR_CODE_MOST, ROLE_NAME_MOST};
use crate::settings::rows::server_webhooks::{DISPLAY_NAME_MOST, WEBHOOK_NAME_MOST};
use crate::settings::scope::{CategoryMove, NewChannelKind};
use crate::settings::text_row::field_key;
use crate::settings::{RowId, ServerTarget};

impl Shell {
    /// A channel's access switch flipped: at once (§8), the role's other switches as they are.
    pub(super) fn server_switch(&mut self, row: RowId, on: bool) {
        if self.role_switch(row, on) {
            return;
        }
        let RowId::ChannelAccess(channel, role, bit) = row else {
            return;
        };
        let Some(access) = self.server_facts().and_then(|facts| {
            let listed = facts.channel(channel)?.access.clone();
            listed
                .into_iter()
                .find(|(id, _)| *id == role)
                .map(|(_, access)| access)
        }) else {
            return;
        };
        self.server_send(
            row,
            ServerTarget::ChannelAccess {
                channel,
                role,
                access: access.with(bit, on),
            },
        );
    }

    /// An action row, or a destructive row's confirmation, on server settings. Returns whether
    /// it was one of theirs.
    pub(super) fn server_action(&mut self, row: RowId, tx: &mut Tx) -> bool {
        let Some(facts) = self.server_facts() else {
            return false;
        };
        match row {
            RowId::NewChannelCreate => {
                let form = &facts.new_channel;
                if form.name.is_empty() {
                    tx.focus(RowId::NewChannelName.key(), true);
                    return true;
                }
                let kind = if form.voice {
                    NewChannelKind::Voice
                } else {
                    NewChannelKind::Text
                };
                self.server_send(
                    row,
                    ServerTarget::CreateChannel {
                        name: form.name.clone(),
                        kind: Some(kind),
                        parent: form.parent,
                    },
                );
            }
            RowId::ChannelRemoveRole(channel, role) => {
                self.server_send(row, ServerTarget::ChannelRoleRemoved { channel, role });
            }
            RowId::DeleteChannel(channel) => {
                self.server_send(row, ServerTarget::DeleteChannel(channel));
            }
            RowId::ServerMakePublic => {
                self.server_send(
                    row,
                    ServerTarget::Access {
                        public: true,
                        password: None,
                    },
                );
            }
            _ => {
                return self.role_action(row)
                    || self.emoji_action(row)
                    || self.webhook_action(row, tx)
                    || self.audit_action(row);
            }
        }
        true
    }

    /// ↑ or ↓ on a channel or category: it swaps places with its sibling there.
    pub(crate) fn settings_move(&mut self, row: RowId, by: i8, tx: &mut Tx) {
        let RowId::ServerChannel(channel) = row else {
            return;
        };
        let Some(facts) = self.server_facts() else {
            return;
        };
        let around = siblings(&facts, channel);
        let Some(at) = around.iter().position(|c| c.id == channel) else {
            return;
        };
        let next = if by < 0 {
            at.checked_sub(1)
        } else {
            Some(at + 1)
        };
        let (Some(from), Some(to)) = (
            around[at].position,
            next.and_then(|next| around.get(next))
                .and_then(|neighbour| neighbour.position),
        ) else {
            return;
        };
        self.server_send(
            row,
            ServerTarget::MoveChannel {
                channel,
                from,
                to,
                category: CategoryMove::Keep,
            },
        );
        // At an end its arrow that way goes: the other one keeps the keyboard.
        let to_end = next.is_some_and(|next| next == 0 || next + 1 == around.len());
        let kept = if to_end { -by } else { by };
        tx.focus(format!("{}-move-{kept}", row.key()), true);
    }

    /// A server settings text row's saved value, for its field; none when it isn't one.
    pub(super) fn server_text_value(&self, row: RowId) -> Option<String> {
        let facts = self.server_facts()?;
        let value = match row {
            RowId::ServerName => facts.name,
            RowId::CreateCategory | RowId::CreateRole => String::new(),
            RowId::NewWebhookName => facts.new_webhook.0,
            RowId::WebhookDisplayName(id) => {
                facts.webhook(id)?.display_name.clone().unwrap_or_default()
            }
            RowId::NewChannelName => facts.new_channel.name,
            RowId::ChannelName(id) => facts.channel(id)?.name.clone(),
            RowId::ChannelTopic(id) => facts.channel(id)?.topic.clone().unwrap_or_default(),
            RowId::RoleName(id) => facts.role(id)?.name.clone(),
            RowId::RoleColourHex(id) => facts.role(id)?.colour.clone().unwrap_or_default(),
            _ => return None,
        };
        Some(value)
    }

    /// A server settings text row's Save with `text`; returns whether it was one of theirs.
    pub(super) fn server_text_saved(&mut self, row: RowId, text: String, tx: &mut Tx) -> bool {
        let Some(facts) = self.server_facts() else {
            return false;
        };
        let most = match row {
            RowId::ServerName => SERVER_NAME_MOST,
            RowId::ChannelTopic(_) => CHANNEL_TOPIC_MOST,
            RowId::CreateCategory | RowId::NewChannelName | RowId::ChannelName(_) => {
                CHANNEL_NAME_MOST
            }
            RowId::CreateRole | RowId::RoleName(_) => ROLE_NAME_MOST,
            RowId::NewWebhookName => WEBHOOK_NAME_MOST,
            RowId::WebhookDisplayName(_) => DISPLAY_NAME_MOST,
            RowId::RoleColourHex(_) => COLOUR_CODE_MOST,
            _ => return false,
        };
        // A colour code is saved as the backend stores it, so `#0090ff` against a saved
        // `#0090FF` is no change; one that isn't a colour keeps its field open, marked.
        let text = match row {
            RowId::RoleColourHex(_) if !text.is_empty() => match typed_colour(&text) {
                Some(colour) => colour,
                None => return true,
            },
            _ => text,
        };
        if text.chars().count() > most {
            return true;
        }
        let saved = self.server_text_value(row).unwrap_or_default();
        if let Some(panel) = self.settings.as_mut() {
            panel.editing = None;
        }
        tx.focus(row.key(), true);
        // A name can't be empty; an unchanged value sends nothing.
        let empty_name = text.is_empty()
            && !matches!(
                row,
                RowId::ChannelTopic(_) | RowId::RoleColourHex(_) | RowId::WebhookDisplayName(_)
            );
        let creates = matches!(row, RowId::CreateCategory | RowId::CreateRole);
        if empty_name || (saved == text && !creates) {
            return true;
        }
        if self.webhook_text_saved(row, text.clone()) {
            return true;
        }
        let target = match row {
            RowId::ServerName => ServerTarget::Name(text),
            RowId::CreateCategory => ServerTarget::CreateChannel {
                name: text,
                kind: None,
                parent: None,
            },
            RowId::NewChannelName => {
                if let Some(panel) = self.settings.as_mut() {
                    panel.new_channel.name = TextEdit::new(text);
                }
                return true;
            }
            RowId::ChannelName(channel) => ServerTarget::UpdateChannel {
                channel,
                name: text,
                topic: facts.channel(channel).and_then(|c| c.topic.clone()),
            },
            RowId::ChannelTopic(channel) => ServerTarget::UpdateChannel {
                channel,
                name: facts
                    .channel(channel)
                    .map(|c| c.name.clone())
                    .unwrap_or_default(),
                topic: Some(text),
            },
            role_row @ (RowId::CreateRole | RowId::RoleName(_) | RowId::RoleColourHex(_)) => {
                let Some(target) = Shell::role_text_target(role_row, text) else {
                    return false;
                };
                target
            }
            _ => return false,
        };
        self.server_send(row, target);
        true
    }

    /// Server password's Save, once the form's rules hold: the server turns private with it (or
    /// keeps private with the new one), which signs everyone out.
    pub(super) fn server_password_save(&mut self, password: String) {
        self.server_send(
            RowId::PasswordForm,
            ServerTarget::Access {
                public: false,
                password: Some(crate::settings::scope::ServerPassword(password)),
            },
        );
    }

    pub(super) fn server_edit(&mut self, row: RowId, tx: &mut Tx) -> bool {
        let Some(value) = self.server_text_value(row) else {
            return false;
        };
        if let Some(panel) = self
            .settings
            .as_mut()
            .filter(|panel| panel.waiting.is_none())
        {
            panel.editing = Some((row, TextEdit::new(value)));
            tx.focus(field_key(row), true);
        }
        true
    }
}
