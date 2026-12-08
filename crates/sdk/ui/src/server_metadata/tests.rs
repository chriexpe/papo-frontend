//! Source ownership, coalescing and generation behavior without a session runtime or network.

use futures_util::{FutureExt, StreamExt};
use papo_sdk::{ServerAddress, Uuid};

use super::*;

fn account() -> AccountId {
    AccountId::new(
        ServerAddress::parse("https://metadata.example.invalid")
            .unwrap()
            .id(),
        Uuid::from_u128(1),
    )
}

fn image(generation: u64, name: Option<&str>) -> Arc<ResourceSnapshot> {
    let mut image = ResourceSnapshot::empty(Generation::for_test(generation));
    image.server = name.map(|name| {
        Arc::new(ServerRecord {
            id: Uuid::from_u128(2),
            name: Some(name.to_owned()),
            icon_format: Some("png".to_owned()),
            owner_id: Some(Uuid::from_u128(1)),
            public: Some(false),
            owner_username: Some("owner".to_owned()),
            created_at: None,
            channel_count: None,
            member_count: Some(20),
            role_count: Some(3),
        })
    });
    Arc::new(image)
}

#[test]
fn capture_preserves_original_metadata_and_delivers_a_later_commit_once() {
    let initial = image(1, Some("before"));
    let original = initial.server.as_ref().unwrap().clone();
    let (sender, receiver) = watch::channel(initial);
    let mut subscription = subscribe(account(), receiver);
    assert_eq!(subscription.snapshot.account, account());
    assert!(Arc::ptr_eq(
        subscription.snapshot.server.as_ref().unwrap(),
        &original,
    ));

    sender.send_replace(image(1, Some("after")));
    let value = subscription.stream.next().now_or_never().unwrap().unwrap();
    let server = value.server.unwrap();
    assert_eq!(server.name.as_deref(), Some("after"));
    assert_eq!(server.member_count, Some(20));
    assert_eq!(server.channel_count, None);
    assert!(subscription.stream.next().now_or_never().is_none());
    drop(sender);
    assert!(subscription.stream.next().now_or_never().unwrap().is_none());
}

#[test]
fn absent_metadata_and_source_generation_remain_explicit_while_unrelated_commits_stay_silent() {
    let (sender, receiver) = watch::channel(image(1, None));
    let mut subscription = subscribe(account(), receiver);
    assert!(subscription.snapshot.server.is_none());
    sender.send_replace(image(1, Some("server")));
    let known = subscription.stream.next().now_or_never().unwrap().unwrap();

    let mut unrelated = image(1, Some("server")).as_ref().clone();
    unrelated.version = 99;
    sender.send_replace(Arc::new(unrelated));
    assert!(subscription.stream.next().now_or_never().is_none());

    sender.send_replace(image(2, Some("server")));
    let next = subscription.stream.next().now_or_never().unwrap().unwrap();
    assert_eq!(next.account, known.account);
    assert_eq!(next.server, known.server);
    assert_eq!(next.generation, Generation::for_test(2));
}
