//! Who a row names: an author or a mentioned person by their nickname, else their username;
//! an empty nickname counts as none (a profile read-back may state "").

use std::sync::Arc;

use imbl::Vector;
use papo_sdk::{Generation, ResourceSnapshot, UserSummary, Uuid};

use super::{find_part, key, message, runtime, until_idle};
use crate::design::MessageLayout;

#[test]
fn an_empty_nickname_names_the_person_by_their_username() {
    let lia = Uuid::from_u128(0xa1);
    let own = key().account.user();
    let person = |id: Uuid, username: &str, nickname: &str| UserSummary {
        id: Some(id.to_string()),
        username: Some(username.to_owned()),
        nickname: nickname.into(),
        roles: Some(Vec::new()),
        ..UserSummary::default()
    };
    let resources = ResourceSnapshot::fixture(
        Generation::for_test(1),
        None,
        Vec::new(),
        Vec::new(),
        vec![person(own, "me", ""), person(lia, "lia", "")],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        own,
    )
    .unwrap();
    let body = format!("hi {}", papo_sdk::mentions::encode_user_mention(lia));
    let items: Vector<_> = [message(1, &lia.to_string(), 60, &body)]
        .into_iter()
        .collect();
    let mut rt = runtime(items, MessageLayout::default());
    rt.update(|host, _tx| host.open.resources = Some(Arc::new(resources)));
    until_idle(&mut rt);
    let name = find_part(&rt, 1, "name").and_then(|name| name.text);
    assert_eq!(name.as_deref(), Some("lia"));
    let shown = rt
        .elements()
        .into_iter()
        .filter_map(|element| element.text)
        .any(|text| text.contains("@lia"));
    assert!(shown, "the mention names lia too");
}
