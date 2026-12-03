//! The channel list's order rules, from a synthetic server.

use papo_sdk::{ChannelKind, Uuid};

use super::{category_move_to, drawn_order, siblings};
use crate::settings::rows::server::{ChannelFacts, ServerFacts};

fn channel(n: u128, kind: ChannelKind, position: i64, parent: Option<u128>) -> ChannelFacts {
    ChannelFacts {
        id: Uuid::from_u128(n),
        name: format!("c{n}"),
        kind,
        topic: None,
        parent: parent.map(Uuid::from_u128),
        position: Some(position),
        access: Vec::new(),
    }
}

/// 1 general, 2 voice, 3 Category A (4 news in it), 5 Category B (empty), and 6, whose
/// category isn't listed.
fn server() -> ServerFacts {
    ServerFacts {
        channels: vec![
            channel(1, ChannelKind::Text, 1, None),
            channel(2, ChannelKind::Voice, 2, None),
            channel(3, ChannelKind::Category, 3, None),
            channel(4, ChannelKind::Text, 4, Some(3)),
            channel(5, ChannelKind::Category, 5, None),
            channel(6, ChannelKind::Text, 6, Some(99)),
        ],
        ..ServerFacts::default()
    }
}

fn ids(found: &[&ChannelFacts]) -> Vec<u128> {
    found.iter().map(|c| c.id.as_u128()).collect()
}

#[test]
fn the_list_runs_loose_channels_then_each_category_with_its_own() {
    let facts = server();
    assert_eq!(ids(&drawn_order(&facts)), [1, 2, 6, 3, 4, 5]);
    assert_eq!(ids(&siblings(&facts, Uuid::from_u128(2))), [1, 2]);
    assert_eq!(ids(&siblings(&facts, Uuid::from_u128(5))), [3, 5]);
    assert_eq!(ids(&siblings(&facts, Uuid::from_u128(4))), [4]);
}

#[test]
fn a_channel_moved_into_a_category_lands_after_its_channels_or_under_it() {
    let facts = server();
    let general = Uuid::from_u128(1);
    // After news (4), one up as general leaves position 1.
    assert_eq!(
        category_move_to(&facts, general, Some(Uuid::from_u128(3))),
        Some(4)
    );
    // Into the empty Category B (5): right under it.
    assert_eq!(
        category_move_to(&facts, general, Some(Uuid::from_u128(5))),
        Some(5)
    );
    // News out of its category: after the last loose channel (voice, 2).
    assert_eq!(category_move_to(&facts, Uuid::from_u128(4), None), Some(3));
}
