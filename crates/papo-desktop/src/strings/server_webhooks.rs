//! The strings of server settings' Webhooks (`docs/design.md` §8) and the image editor's
//! webhook title. The catalog entries are `server.*` and `editor.webhook_image`. Drafts for
//! Christian's review (2026-12-03): the design drafted none for this page.

use super::{I18N, Key, catalog};

/// "Webhooks"
pub(crate) fn server_webhooks() -> &'static str {
    text!("server.webhooks")
}

/// "Posting from other apps"
pub(crate) fn server_webhooks_summary() -> &'static str {
    text!("server.webhooks_summary")
}

/// "New webhook"
pub(crate) fn server_new_webhook() -> &'static str {
    text!("server.new_webhook")
}

/// "Webhook"
pub(crate) fn server_webhook() -> &'static str {
    text!("server.webhook")
}

/// "Create webhook"
pub(crate) fn server_create_webhook() -> &'static str {
    text!("server.create_webhook")
}

/// "An address other apps post into one channel with"
pub(crate) fn server_create_webhook_sub() -> &'static str {
    text!("server.create_webhook_sub")
}

/// "Reading the server's webhooks…"
pub(crate) fn server_webhooks_loading() -> &'static str {
    text!("server.webhooks_loading")
}

/// "Couldn't read the webhooks. Try again"
pub(crate) fn server_webhooks_failed() -> &'static str {
    text!("server.webhooks_failed")
}

/// "No webhooks"
pub(crate) fn server_no_webhooks() -> &'static str {
    text!("server.no_webhooks")
}

/// "Name"
pub(crate) fn server_webhook_name() -> &'static str {
    text!("server.webhook_name")
}

/// "Fixed once the webhook is made"
pub(crate) fn server_webhook_name_sub() -> &'static str {
    text!("server.webhook_name_sub")
}

/// "Webhook name"
pub(crate) fn server_webhook_name_placeholder() -> &'static str {
    text!("server.webhook_name_placeholder")
}

/// "Channel"
pub(crate) fn server_webhook_channel() -> &'static str {
    text!("server.webhook_channel")
}

/// "Where its messages go"
pub(crate) fn server_webhook_channel_sub() -> &'static str {
    text!("server.webhook_channel_sub")
}

/// "Choose a channel"
pub(crate) fn server_choose_channel() -> &'static str {
    text!("server.choose_channel")
}

/// "No channel"
pub(crate) fn server_no_channel() -> &'static str {
    text!("server.no_channel")
}

/// "Copy these now: the token shows only once"
pub(crate) fn server_webhook_once() -> &'static str {
    text!("server.webhook_once")
}

/// "Address"
pub(crate) fn server_webhook_url() -> &'static str {
    text!("server.webhook_url")
}

/// "Token"
pub(crate) fn server_webhook_token() -> &'static str {
    text!("server.webhook_token")
}

/// "Anyone with it can post as this webhook: keep it like a password"
pub(crate) fn server_webhook_token_sub() -> &'static str {
    text!("server.webhook_token_sub")
}

/// "Display name"
pub(crate) fn server_webhook_display_name() -> &'static str {
    text!("server.webhook_display_name")
}

/// "Shown on its messages; empty shows its name"
pub(crate) fn server_webhook_display_name_sub() -> &'static str {
    text!("server.webhook_display_name_sub")
}

/// "A webhook stays in the channel it was made for"
pub(crate) fn server_webhook_channel_fixed() -> &'static str {
    text!("server.webhook_channel_fixed")
}

/// "Revoke webhook"
pub(crate) fn server_revoke_webhook() -> &'static str {
    text!("server.revoke_webhook")
}

/// "Its token stops working"
pub(crate) fn server_revoke_webhook_sub() -> &'static str {
    text!("server.revoke_webhook_sub")
}

/// "Revoke {{name}}? Whatever posts with its token stops working."
pub(crate) fn server_revoke_webhook_question(name: &str) -> String {
    template!("server.revoke_webhook_question", "name" => name)
}

/// "Revoke"
pub(crate) fn server_revoke() -> &'static str {
    text!("server.revoke")
}

/// "Copy"
pub(crate) fn server_copy() -> &'static str {
    text!("server.copy")
}

/// "Copy the {{what}}"
pub(crate) fn server_copy_spoken(what: &str) -> String {
    template!("server.copy_spoken", "what" => what)
}

/// "Webhook image"
pub(crate) fn editor_webhook_image() -> &'static str {
    text!("editor.webhook_image")
}

/// "Reveal"
pub(crate) fn server_reveal() -> &'static str {
    text!("server.reveal")
}

/// "Hide"
pub(crate) fn server_hide() -> &'static str {
    text!("server.hide")
}

/// "Reveal the {{what}}"
pub(crate) fn server_reveal_spoken(what: &str) -> String {
    template!("server.reveal_spoken", "what" => what)
}

/// "Hide the {{what}}"
pub(crate) fn server_hide_spoken(what: &str) -> String {
    template!("server.hide_spoken", "what" => what)
}
