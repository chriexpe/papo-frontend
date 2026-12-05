//! Reading audit entries: deeds, families, removals and times.

use std::collections::BTreeMap;

use papo_sdk::Uuid;
use papo_sdk::operations::audit::AuditLogEntry;
use serde_json::{Value, json};

use super::{AuditDeed, AuditEvent, AuditFamily, Change};

fn entry(action: &str, metadata: Value, target: Option<Uuid>) -> AuditLogEntry {
    let metadata: BTreeMap<String, Value> = serde_json::from_value(metadata).expect("an object");
    AuditLogEntry {
        id: Some(Uuid::from_u128(1).to_string()),
        actor_username: Some("tomas".into()),
        action: Some(action.into()),
        entity_type: None,
        target_user_id: target.map(|id| id.to_string()),
        metadata: Some(metadata),
        created_at: Some("2026-12-03T10:00:00Z".into()),
    }
}

#[test]
fn a_deleted_message_is_a_removal_in_its_channel() {
    let channel = Uuid::from_u128(7);
    let event = AuditEvent::of(&entry(
        "message.delete",
        json!({ "channel_id": channel.to_string() }),
        None,
    ));
    assert_eq!(
        event.deed,
        AuditDeed::Message {
            change: Change::Deleted,
            by_webhook: false
        }
    );
    assert_eq!(event.channel, Some(channel));
    assert_eq!(event.family, Some(AuditFamily::Messages));
    assert!(event.removes);
    assert_eq!(event.actor.as_deref(), Some("tomas"));
    assert_eq!(event.at_us, Some(1_796_292_000_000_000));
}

#[test]
fn a_role_given_names_its_role_and_target() {
    let (role, person) = (Uuid::from_u128(3), Uuid::from_u128(4));
    let event = AuditEvent::of(&entry(
        "user_role.assign",
        json!({ "role_id": role.to_string() }),
        Some(person),
    ));
    assert_eq!(
        event.deed,
        AuditDeed::RoleMember {
            role: Some(role),
            given: true
        }
    );
    assert_eq!(event.target, Some(person));
    assert!(!event.removes);
}

#[test]
fn a_deleted_role_has_no_name_and_an_unknown_action_keeps_its_code() {
    let gone = AuditEvent::of(&entry("role.delete", json!({}), None));
    assert_eq!(
        gone.deed,
        AuditDeed::Role {
            change: Change::Deleted,
            name: None
        }
    );
    let odd = AuditEvent::of(&entry("sticker.create", json!({}), None));
    assert_eq!(odd.deed, AuditDeed::Unknown("sticker.create".into()));
    assert_eq!(odd.family, None);
}

#[test]
fn families_follow_the_action_prefix() {
    assert_eq!(AuditFamily::of("media.upload"), Some(AuditFamily::Messages));
    assert_eq!(
        AuditFamily::of("user_role.remove"),
        Some(AuditFamily::Roles)
    );
    assert_eq!(
        AuditFamily::of("auth.connection_drop"),
        Some(AuditFamily::Members)
    );
    assert_eq!(AuditFamily::of("webhook.revoke"), Some(AuditFamily::Server));
}

#[test]
fn a_webhook_s_message_and_a_moderation_block_have_no_person_acting() {
    let channel = Uuid::from_u128(7);
    let by_webhook = AuditEvent::of(&entry(
        "message.create",
        json!({ "channel_id": channel.to_string(), "webhook_id": Uuid::from_u128(8).to_string() }),
        None,
    ));
    assert_eq!(by_webhook.actor, None);
    let author = Uuid::from_u128(4);
    let blocked = AuditEvent::of(&entry(
        "message.moderation_blocked",
        json!({}),
        Some(author),
    ));
    assert_eq!(blocked.actor, None);
    assert_eq!(blocked.target, Some(author));
}
