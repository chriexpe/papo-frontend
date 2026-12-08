//! Deterministic payload bounds and forward recovery; socket ordering and process gates are integration tests.

use super::*;

#[test]
fn payload_bytes_and_stable_local_dependencies_round_trip_without_borrowed_files() {
    let id = Uuid::from_u128(1);
    let kind = OperationKind::Message(OutgoingMessage {
        reply_to: Some(MessageTarget::Local(id)),
        attachments: vec![OutgoingAttachment::from_bytes(
            "SPOILER_pixel.png",
            vec![0, 255, 1],
        )],
        ..Default::default()
    });
    let json = serde_json::to_vec(&kind).unwrap();
    let restored: OperationKind = serde_json::from_slice(&json).unwrap();
    assert_eq!(restored.dependency(), Some(id));
    let OperationKind::Message(message) = restored else {
        panic!("creation payload changed");
    };
    assert_eq!(
        message.attachments[0].inline_bytes(),
        Some([0, 255, 1].as_slice())
    );
    assert_eq!(message.attachments[0].filename, "SPOILER_pixel.png");
}

#[test]
fn a_spoiler_survives_the_durable_payload_and_is_sent_by_its_multipart_index() {
    let message = OutgoingMessage {
        attachments: vec![
            OutgoingAttachment::from_bytes("plain.png", vec![1]),
            OutgoingAttachment::from_bytes("hidden.png", vec![2]).with_spoiler(true),
            OutgoingAttachment::from_bytes("also-hidden.png", vec![3]).with_spoiler(true),
        ],
        ..Default::default()
    };
    let json = serde_json::to_vec(&OperationKind::Message(message)).unwrap();
    let OperationKind::Message(restored) = serde_json::from_slice(&json).unwrap() else {
        panic!("creation payload changed");
    };
    let spoilers: Vec<bool> = restored
        .attachments
        .iter()
        .map(OutgoingAttachment::spoiler)
        .collect();
    assert_eq!(spoilers, [false, true, true]);
    assert_eq!(restored.spoiler_indices(), [1, 2]);
    assert!(
        OutgoingMessage::default().spoiler_indices().is_empty(),
        "no list without a spoiler"
    );
    // A file that is not a spoiler stores nothing for it.
    let plain = serde_json::to_string(&OutgoingAttachment::from_bytes("a.png", vec![])).unwrap();
    assert!(!plain.contains("spoiler"), "{plain}");
}

#[test]
fn a_file_an_embed_shows_cannot_be_a_spoiler() {
    let embed: papo_api::wire::EmbedInput = serde_json::from_value(serde_json::json!({
        "image": { "attachment_name": "shown.png" }
    }))
    .unwrap();
    let message = |spoiler: bool| {
        OperationKind::Message(OutgoingMessage {
            embeds: vec![embed.clone()],
            attachments: vec![
                OutgoingAttachment::from_bytes("shown.png", vec![1]).with_spoiler(spoiler),
                OutgoingAttachment::from_bytes("other.png", vec![2]).with_spoiler(true),
            ],
            ..Default::default()
        })
    };
    assert!(message(false).validate().is_ok());
    assert!(matches!(
        message(true).validate(),
        Err(OutgoingError::InvalidInput)
    ));
}

#[test]
fn invalid_filenames_text_bounds_and_ambiguous_reaction_ids_are_rejected() {
    for filename in ["", "../x", "a\\b", "a\r\nb", "a\0b"] {
        let kind = OperationKind::Message(OutgoingMessage {
            attachments: vec![OutgoingAttachment::from_bytes(filename, vec![])],
            ..Default::default()
        });
        assert!(matches!(kind.validate(), Err(OutgoingError::InvalidInput)));
    }
    let text = OperationKind::Message(OutgoingMessage {
        content: "x".repeat(8193),
        ..Default::default()
    });
    assert!(text.validate().is_err());
    let target = MessageTarget::Remote(Uuid::from_u128(1));
    for (emoji_id, unicode) in [(None, None), (Some(Uuid::from_u128(2)), Some("x".into()))] {
        assert!(
            OperationKind::Reaction {
                target,
                emoji_id,
                unicode,
                add: true
            }
            .validate()
            .is_err()
        );
    }
}

#[test]
fn v1_upgrade_recovers_only_sending_and_keeps_intents_and_full_durability() {
    let mut db = rusqlite::Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("../state_v1.sql")).unwrap();
    db.pragma_update(None, "user_version", 1).unwrap();
    db.execute("INSERT INTO servers(id,canonical_address,position,added_at_us) VALUES(zeroblob(16),'https://example.invalid',0,0)",[]).unwrap();
    db.execute("INSERT INTO accounts(server_id,user_id,username,position,created_at_us) VALUES(zeroblob(16),zeroblob(16),'fixture',0,0)",[]).unwrap();
    for (index, state) in ["Queued", "Sending", "Sent", "Unknown", "Failed"]
        .into_iter()
        .enumerate()
    {
        db.execute("INSERT INTO operations(local_id,server_id,user_id,channel_id,kind,payload,state,created_at_us) VALUES(?1,zeroblob(16),zeroblob(16),zeroblob(16),'sdk-v1',x'0102',?2,0)",rusqlite::params![Uuid::from_u128(index as u128).as_bytes(),state]).unwrap();
    }
    crate::state_schema::migrate(&mut db).unwrap();
    crate::state_schema::migrate(&mut db).unwrap();
    let states: Vec<String> = db
        .prepare("SELECT state FROM operations ORDER BY rowid")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(states, ["Queued", "Unknown", "Sent", "Unknown", "Failed"]);
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM operations WHERE payload=x'0102'",
            [],
            |r| r.get::<_, u32>(0)
        )
        .unwrap(),
        5
    );
    assert_eq!(
        db.pragma_query_value(None, "synchronous", |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
}

#[test]
fn unicode_reaction_limit_uses_backend_runes_not_utf8_bytes() {
    let target = MessageTarget::Remote(Uuid::from_u128(1));
    assert!(
        OperationKind::Reaction {
            target,
            emoji_id: None,
            unicode: Some("👍".repeat(16)),
            add: true
        }
        .validate()
        .is_ok()
    );
    assert!(
        OperationKind::Reaction {
            target,
            emoji_id: None,
            unicode: Some("👍".repeat(17)),
            add: true
        }
        .validate()
        .is_err()
    );
}
