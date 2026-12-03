//! Server settings › Webhooks, headless: the list read when the page opens, a new webhook's
//! page showing its address and token once, New webhook needing its name and channel, and the
//! panel staying open while a creation waits for its token.

use super::server_roles::on;
use super::*;
use crate::settings::rows::server::WebhookFacts;
use crate::settings::{PageId, RowId};

fn shown(rt: &Runtime<Shell>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

fn hook(rt: &Runtime<Shell>) -> WebhookFacts {
    WebhookFacts {
        id: Uuid::from_u128(0xB00),
        name: "deploys".to_owned(),
        display_name: None,
        channel: Some(rt.state.tabs.shown().unwrap().key.channel),
    }
}

#[test]
fn the_webhooks_show_once_read_with_their_channel() {
    let mut rt = on(PageId::ServerWebhooks);
    assert!(shown(&rt, "settings-nav-ServerWebhooks"));
    assert!(tree(&rt).contains("Reading the server's webhooks"));
    let webhook = hook(&rt);
    rt.update(move |shell, _tx| shell.webhooks_for_test(vec![webhook]));
    rt.frame(FRAME_S);
    assert!(shown(
        &rt,
        &RowId::ServerWebhookItem(Uuid::from_u128(0xB00)).key()
    ));
    assert!(tree(&rt).contains("#general"));
}

#[test]
fn a_new_webhook_shows_its_token_once_on_its_page() {
    let mut rt = on(PageId::ServerWebhooks);
    rt.update(|shell, _tx| shell.webhooks_for_test(Vec::new()));
    let webhook = hook(&rt);
    let id = webhook.id;
    rt.update(move |shell, _tx| shell.webhook_made_for_test(webhook, "token-once"));
    rt.frame(FRAME_S);
    assert_eq!(
        rt.state.settings().unwrap().page(),
        PageId::ServerWebhook(id)
    );
    assert!(shown(&rt, &RowId::WebhookUrl(id).key()));
    assert!(shown(
        &rt,
        &format!("{}-copy", RowId::WebhookToken(id).key())
    ));
    assert!(shown(&rt, &RowId::RevokeWebhook(id).key()));
    // Leaving the page forgets it: coming back shows no token.
    rt.update(|shell, tx| shell.settings_page(PageId::ServerWebhooks, tx));
    rt.update(move |shell, tx| shell.settings_page(PageId::ServerWebhook(id), tx));
    rt.frame(FRAME_S);
    assert!(rt.state.settings().unwrap().made_webhook.is_none());
    assert!(!shown(&rt, &RowId::WebhookToken(id).key()));
    assert!(shown(&rt, &RowId::WebhookDisplayName(id).key()));
}

#[test]
fn create_webhook_without_a_name_sends_nothing_and_asks_for_it() {
    let mut rt = on(PageId::ServerNewWebhook);
    rt.update(|shell, tx| shell.settings_action(RowId::NewWebhookCreate, tx));
    rt.frame(FRAME_S);
    assert!(rt.state.settings().unwrap().waiting.is_none());
    let focused = rt
        .elements()
        .into_iter()
        .find(|element| element.focused)
        .and_then(|element| element.key);
    assert_eq!(
        focused.as_deref(),
        Some(RowId::NewWebhookName.key().as_str())
    );
}

#[test]
fn a_failed_read_again_keeps_the_webhooks_and_the_new_one_s_page() {
    let mut rt = on(PageId::ServerWebhooks);
    let webhook = hook(&rt);
    let id = webhook.id;
    // Made before the list was read, and the read after it fails.
    rt.update(move |shell, _tx| shell.webhook_made_for_test(webhook, "token-once"));
    rt.update(|shell, _tx| shell.webhooks_read_failed_for_test());
    rt.frame(FRAME_S);
    assert_eq!(
        rt.state.settings().unwrap().page(),
        PageId::ServerWebhook(id)
    );
    assert!(shown(&rt, &RowId::WebhookToken(id).key()));
    assert!(shown(&rt, &RowId::WebhookDisplayName(id).key()));
}

#[test]
fn a_webhook_revoked_elsewhere_leaves_its_page_for_the_list() {
    let mut rt = on(PageId::ServerWebhooks);
    let webhook = hook(&rt);
    let id = webhook.id;
    rt.update(move |shell, _tx| shell.webhooks_for_test(vec![webhook]));
    rt.update(move |shell, tx| shell.settings_page(PageId::ServerWebhook(id), tx));
    rt.frame(FRAME_S);
    assert_eq!(
        rt.state.settings().unwrap().page(),
        PageId::ServerWebhook(id)
    );
    rt.update(|shell, _tx| shell.webhooks_for_test(Vec::new()));
    rt.frame(FRAME_S);
    assert_eq!(rt.state.settings().unwrap().page(), PageId::ServerWebhooks);
}

#[test]
fn a_new_webhook_s_token_shows_as_dots_until_reveal() {
    let mut rt = on(PageId::ServerWebhooks);
    rt.update(|shell, _tx| shell.webhooks_for_test(Vec::new()));
    let webhook = hook(&rt);
    let id = webhook.id;
    rt.update(move |shell, _tx| shell.webhook_made_for_test(webhook, "token-once"));
    rt.frame(FRAME_S);
    assert!(
        !tree(&rt).contains("token-once"),
        "hidden: not in the page at all"
    );
    navigation::click(
        &mut rt,
        &format!("{}-reveal", RowId::WebhookToken(id).key()),
    );
    assert!(tree(&rt).contains("token-once"));
    navigation::click(
        &mut rt,
        &format!("{}-reveal", RowId::WebhookToken(id).key()),
    );
    assert!(!tree(&rt).contains("token-once"));
}

#[test]
fn settings_stay_open_while_a_new_webhook_is_created_so_its_token_is_not_lost() {
    let mut rt = on(PageId::ServerNewWebhook);
    // Create sent: it waits for the answer that carries the token.
    rt.update(|shell, _tx| {
        shell.settings.as_mut().unwrap().waiting = Some(RowId::NewWebhookCreate);
    });
    rt.frame(FRAME_S);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(FRAME_S);
    rt.update(Shell::dismiss_settings);
    rt.update(Shell::toggle_server_settings);
    rt.update(Shell::toggle_settings);
    rt.frame(FRAME_S);
    assert!(
        shown(&rt, "settings-close"),
        "Escape, a press outside, either ⚙ and Ctrl+, wait for the answer"
    );
    // The answer lands: the token shows, and the panel closes as before.
    let webhook = hook(&rt);
    let id = webhook.id;
    rt.update(move |shell, _tx| {
        shell.settings.as_mut().unwrap().waiting = None;
        shell.webhook_made_for_test(webhook, "token-once");
    });
    rt.frame(FRAME_S);
    assert!(shown(&rt, &RowId::WebhookToken(id).key()));
    rt.update(Shell::dismiss_settings);
    rt.frame(FRAME_S);
    assert!(rt.state.settings().is_none());
}
