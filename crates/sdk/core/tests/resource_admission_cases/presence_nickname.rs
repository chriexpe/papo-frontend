//! A live presence update's nickname is the person's nickname: the event replay admits it
//! into the shared user record (a blank one clears it, an omitted one changes nothing), and
//! the account's own reaches its saved name.

use super::{Account, Result};
use papo_api::{
    Uuid,
    gateway::{KnownEvent, PresenceUpdateEvent},
};
use papo_sdk::ResourceSnapshot;
use std::sync::Arc;

async fn published(
    account: &Account<'_>,
    predicate: impl Fn(&ResourceSnapshot) -> bool,
) -> Result<Arc<ResourceSnapshot>> {
    let mut resources = account.session.subscribe_resources();
    loop {
        let snapshot = resources.borrow_and_update().clone();
        if predicate(&snapshot) {
            return Ok(snapshot);
        }
        resources.changed().await?;
    }
}

async fn presence(account: &Account<'_>, user: Uuid, nickname: Option<&str>) -> Result {
    account
        .server()
        .emit_event(KnownEvent::PresenceUpdate(Box::new(PresenceUpdateEvent {
            user_id: user.to_string(),
            status: "online".into(),
            nickname: nickname.map(str::to_owned),
            ..PresenceUpdateEvent::default()
        })))
        .await?;
    Ok(())
}

/// Whether `snapshot` knows `user` with exactly `expected` as their nickname.
fn nicknamed(snapshot: &ResourceSnapshot, user: Uuid, expected: Option<&str>) -> bool {
    snapshot
        .users
        .get(user)
        .is_some_and(|user| user.nickname.as_deref() == expected)
}

#[test]
fn a_presence_nickname_sets_and_a_blank_one_clears_the_persons_nickname() -> Result {
    let fixture = super::fixture()?;
    fixture.run(async {
        let first = Account::start(&fixture, "nick-first").await?;
        let handle = fixture.client().handle();
        let auth = handle.auth(first.session.account().server())?;
        super::register(&auth, "nick-second").await?;
        let second = super::login(&auth, "nick-second").await?.account().user();
        published(&first, |snapshot| snapshot.users.get(second).is_some()).await?;

        presence(&first, second, Some("Lia")).await?;
        published(&first, |snapshot| nicknamed(snapshot, second, Some("Lia"))).await?;

        // A presence update without a nickname says nothing about it.
        presence(&first, second, None).await?;
        // The backend's blank nickname after a profile save without one.
        presence(&first, second, Some("")).await?;
        let cleared = published(&first, |snapshot| nicknamed(snapshot, second, None)).await?;
        let user = cleared.users.get(second).expect("known");
        assert_eq!(
            user.username.as_deref(),
            Some("nick-second"),
            "only the nickname"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn the_accounts_own_presence_nickname_renames_its_saved_account() -> Result {
    let fixture = super::fixture()?;
    fixture.run(async {
        let first = Account::start(&fixture, "nick-own").await?;
        let mut registry = fixture.client().handle().subscribe_registry();
        presence(&first, first.own(), Some("Primeiro")).await?;
        loop {
            let named = registry.borrow_and_update().accounts.iter().any(|saved| {
                saved.id == first.session.account()
                    && saved.display_name.as_deref() == Some("Primeiro")
            });
            if named {
                break;
            }
            registry.changed().await?;
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

/// The saved account's name for `first`'s account, as the registry states it now.
fn saved_name(fixture: &super::fixture::Fixture, first: &Account<'_>) -> Option<String> {
    fixture
        .client()
        .handle()
        .subscribe_registry()
        .borrow()
        .accounts
        .iter()
        .find(|saved| saved.id == first.session.account())
        .and_then(|saved| saved.display_name.clone())
}

#[test]
fn two_quick_renames_leave_the_saved_account_with_the_newer() -> Result {
    let fixture = super::fixture()?;
    fixture.run(async {
        let first = Account::start(&fixture, "nick-twice").await?;
        presence(&first, first.own(), Some("Older")).await?;
        presence(&first, first.own(), Some("Newer")).await?;
        published(&first, |snapshot| {
            nicknamed(snapshot, first.own(), Some("Newer"))
        })
        .await?;
        let mut registry = fixture.client().handle().subscribe_registry();
        while saved_name(&fixture, &first).as_deref() != Some("Newer") {
            registry.changed().await?;
        }
        // Whatever ran last wrote what the record said then: the newer name stays.
        for _ in 0..20 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            assert_eq!(saved_name(&fixture, &first).as_deref(), Some("Newer"));
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn signing_out_right_after_a_rename_does_not_wait_on_its_save() -> Result {
    let fixture = super::fixture()?;
    fixture.run(async {
        let first = Account::start(&fixture, "nick-leaving").await?;
        presence(&first, first.own(), Some("Leaving")).await?;
        published(&first, |snapshot| {
            nicknamed(snapshot, first.own(), Some("Leaving"))
        })
        .await?;
        let auth = first.session.auth();
        tokio::time::timeout(std::time::Duration::from_secs(10), auth.logout()).await??;
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
