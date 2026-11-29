//! The last place across a reopened profile, and with the removal of what
//! it belongs to.

use super::*;
use crate::UnixMicros;
use crate::storage_tests::{Fixture, account, address};

fn channel(index: u128) -> Uuid {
    Uuid::from_u128(index)
}

/// A fixture with `servers` saved, each with `accounts` signed in.
fn saved(servers: u32, accounts: u128) -> (Fixture, Vec<AccountId>) {
    let fixture = Fixture::new();
    let mut ids = Vec::new();
    fixture.runtime().block_on(async {
        let registry = fixture.storage().registry();
        for index in 1..=servers {
            let server = address(index);
            registry
                .add_server(server.clone(), UnixMicros(i64::from(index)))
                .await
                .unwrap();
            for user in 1..=accounts {
                let id = account(&server, user);
                registry
                    .add_account(id, "fixture".into(), None, None, true, UnixMicros(10))
                    .await
                    .unwrap();
                ids.push(id);
            }
        }
    });
    (fixture, ids)
}

#[test]
fn a_channel_and_its_server_survive_a_reopen_and_each_account_keeps_its_own() {
    let (mut fixture, ids) = saved(1, 2);
    let (first, second) = (ids[0], ids[1]);
    fixture.runtime().block_on(async {
        let registry = fixture.storage().registry();
        assert_eq!(
            registry.remembered_place().await.unwrap(),
            RememberedPlace::default()
        );
        registry.remember_channel(first, channel(7)).await.unwrap();
        registry.remember_channel(first, channel(8)).await.unwrap();
        registry.remember_channel(second, channel(9)).await.unwrap();
    });
    fixture.reopen();
    fixture.runtime().block_on(async {
        let remembered = fixture
            .storage()
            .registry()
            .remembered_place()
            .await
            .unwrap();
        assert_eq!(remembered.place, Some(LastPlace::Server(first.server())));
        assert_eq!(remembered.channel_for(first), Some(channel(8)));
        assert_eq!(remembered.channel_for(second), Some(channel(9)));
        assert_eq!(remembered.channels.len(), 2);
    });
}

#[test]
fn direct_keeps_its_conversation_and_the_last_call_wins() {
    let (fixture, ids) = saved(2, 1);
    fixture.runtime().block_on(async {
        let registry = fixture.storage().registry();
        let direct = LastPlace::Direct {
            conversation: Some(LastConversation::new(ids[1], channel(5))),
        };
        registry.remember_channel(ids[0], channel(1)).await.unwrap();
        registry.remember_place(direct).await.unwrap();
        let remembered = registry.remembered_place().await.unwrap();
        assert_eq!(remembered.place, Some(direct));
        assert_eq!(remembered.channel_for(ids[0]), Some(channel(1)));
    });
}

#[test]
fn an_account_hidden_for_removal_leaves_direct_its_list_and_its_channel_goes() {
    let (fixture, ids) = saved(1, 2);
    let (going, staying) = (ids[0], ids[1]);
    fixture.runtime().block_on(async {
        let registry = fixture.storage().registry();
        registry.remember_channel(going, channel(1)).await.unwrap();
        registry
            .remember_channel(staying, channel(2))
            .await
            .unwrap();
        let direct = LastPlace::Direct {
            conversation: Some(LastConversation::new(going, channel(3))),
        };
        registry.remember_place(direct).await.unwrap();
        let removals = fixture.storage().removals();
        removals.begin_account(going).await.unwrap();
        let hidden = registry.remembered_place().await.unwrap();
        assert_eq!(hidden.place, Some(LastPlace::Direct { conversation: None }));
        assert_eq!(hidden.channel_for(going), None);
        assert_eq!(hidden.channel_for(staying), Some(channel(2)));
        assert!(matches!(
            registry.remember_channel(going, channel(4)).await,
            Err(StorageError::NotFound)
        ));
        assert!(matches!(
            registry.remember_place(direct).await,
            Err(StorageError::NotFound)
        ));
        removals.resume().await.unwrap();
        assert_eq!(registry.remembered_place().await.unwrap(), hidden);
    });
}

#[test]
fn a_removed_server_takes_the_place_and_its_channels_with_it() {
    let (fixture, ids) = saved(2, 1);
    let (going, staying) = (ids[0], ids[1]);
    fixture.runtime().block_on(async {
        let registry = fixture.storage().registry();
        registry
            .remember_channel(staying, channel(2))
            .await
            .unwrap();
        registry.remember_channel(going, channel(1)).await.unwrap();
        let removals = fixture.storage().removals();
        removals.begin_server(going.server()).await.unwrap();
        let hidden = registry.remembered_place().await.unwrap();
        assert_eq!(hidden.place, None, "the server is hidden");
        assert_eq!(hidden.channel_for(going), None);
        removals.resume().await.unwrap();
        let removed = registry.remembered_place().await.unwrap();
        assert_eq!(removed.place, None);
        assert_eq!(removed.channel_for(staying), Some(channel(2)));
        let rows: i64 = registry
            .readers
            .query(registry.path.clone(), |tx| {
                tx.query_row(
                    "SELECT (SELECT count(*) FROM last_place)+(SELECT count(*) FROM last_channels)",
                    [],
                    |row| row.get(0),
                )
            })
            .await
            .unwrap();
        assert_eq!(rows, 1, "only the staying account's channel is left");
    });
}

#[test]
fn a_place_that_is_not_saved_is_refused() {
    let fixture = Fixture::new();
    let server = address(1);
    fixture.runtime().block_on(async {
        let registry = fixture.storage().registry();
        let refused = registry
            .remember_place(LastPlace::Server(server.id()))
            .await;
        assert!(matches!(refused, Err(StorageError::NotFound)));
        let refused = registry
            .remember_channel(account(&server, 1), channel(1))
            .await;
        assert!(matches!(refused, Err(StorageError::NotFound)));
        // Direct without a conversation needs nothing saved.
        registry
            .remember_place(LastPlace::Direct { conversation: None })
            .await
            .unwrap();
    });
}
