//! What a delivery carries: its sender always, its content only with a preview.

use super::{
    NotificationSettings,
    policy::{self, PolicyResources},
    tests::{candidate, fixture},
};
use crate::{Uuid, reading::evidence::ReadEvidence};

#[test]
fn a_delivery_names_its_sender_always_and_carries_content_only_with_a_preview() {
    let dir = tempfile::tempdir().unwrap();
    let (mut client, session) = fixture(dir.path());
    let resources = PolicyResources::from_snapshot(&session.inner.resources.borrow());
    let mut item = candidate();
    item.content = "olá".to_owned();
    item.attachments = vec![papo_api::wire::Attachment::default()];
    let decide = |settings: &NotificationSettings, backend: &papo_api::wire::Notifications| {
        policy::decide(
            &session,
            session.generation(),
            settings,
            backend,
            &item,
            &resources,
            ReadEvidence::Unread,
        )
        .unwrap()
        .unwrap()
    };
    let quiet = decide(
        &NotificationSettings::default(),
        &papo_api::wire::Notifications::default(),
    );
    assert_eq!(quiet.sender.author, Some(Uuid::from_u128(4)));
    assert!(quiet.preview.is_none());
    let open = NotificationSettings {
        preview: true,
        ..NotificationSettings::default()
    };
    let shown = decide(&open, &papo_api::wire::Notifications::default());
    let preview = shown.preview.unwrap();
    assert_eq!(preview.content, "olá");
    assert_eq!(preview.attachments.len(), 1);
    // The account's own switch still keeps the content out, never the sender.
    let account_off = papo_api::wire::Notifications {
        message_preview: Some(false),
        ..papo_api::wire::Notifications::default()
    };
    let held = decide(&open, &account_off);
    assert!(held.preview.is_none());
    assert_eq!(held.sender.author, Some(Uuid::from_u128(4)));
    client.shutdown().unwrap();
}

#[test]
fn a_tap_after_a_reconnect_opens_on_the_connection_the_account_has_now() {
    let dir = tempfile::tempdir().unwrap();
    let (mut client, session) = fixture(dir.path());
    let notifications = session.notifications();
    let item = candidate();
    let now = session.generation();
    let earlier = super::NotificationTarget {
        account: session.account(),
        generation: crate::Generation::for_test(now.get().wrapping_sub(1)),
        channel: item.channel,
        message: item.message,
    };
    assert!(notifications.validate_target(&earlier).is_err());
    let current = notifications.current_target(&earlier).unwrap();
    assert_eq!(current.generation, now);
    assert_eq!(
        (current.channel, current.message),
        (item.channel, item.message)
    );
    let foreign = super::NotificationTarget {
        account: crate::AccountId::new(session.account().server(), Uuid::from_u128(77)),
        ..earlier
    };
    assert!(notifications.current_target(&foreign).is_err());
    client.shutdown().unwrap();
}
