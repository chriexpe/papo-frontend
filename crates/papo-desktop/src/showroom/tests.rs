//! The showroom's data, headless: every line becomes a message with its author, mentions, reply
//! and media resolved through the SDK's converters; the named picks exist; and nothing about it
//! can reach a server.

use papo_sdk::Uuid;
use papo_sdk_ui::{ReplyOriginal, TimelineItem};

use super::{ARCHIVE, DEVELOPMENT, GENERAL, Showroom, TESTING, account, is_sample, picks};
use crate::timeline::local_time::LocalTime;

fn showroom() -> Showroom {
    // Midday, 1 December 2026, at UTC.
    let time = LocalTime::fixed(
        papo_sdk_ui::UtcOffset::from_seconds_east(0).expect("UTC"),
        || 1_796_126_400_000_000,
    );
    Showroom::build(&time)
}

fn messages(showroom: &Showroom, channel: Uuid) -> usize {
    showroom.channel(channel).map_or(0, |channel| {
        channel
            .timeline
            .items
            .iter()
            .filter(|item| matches!(item.as_ref(), TimelineItem::Message { .. }))
            .count()
    })
}

#[test]
fn every_line_of_every_channel_becomes_a_message() {
    let showroom = showroom();
    assert_eq!(messages(&showroom, GENERAL), super::general::LINES.len());
    assert_eq!(messages(&showroom, ARCHIVE), super::archive::LINES.len());
    assert_eq!(
        messages(&showroom, DEVELOPMENT),
        super::development::LINES.len()
    );
    assert_eq!(messages(&showroom, TESTING), super::testing::LINES.len());
}

#[test]
fn the_sdk_admits_every_row() {
    let rows = super::cast::rows();
    assert_eq!(rows.members.len(), 6);
    assert_eq!(rows.channels.len(), 5);
    assert_eq!(rows.roles.len(), 4);
    if let Err(rejection) = papo_sdk::ResourceSnapshot::fictional(rows, super::DANI) {
        panic!("refused: {rejection:?}");
    }
}

#[test]
fn the_people_and_roles_resolve_as_a_sessions_do() {
    let showroom = showroom();
    let resources = &showroom.resources;
    for person in [
        super::cast::CECILIA,
        super::cast::BIA,
        super::cast::NANDO,
        super::cast::IRIS,
        super::cast::RAVI,
        super::DANI,
    ] {
        assert!(resources.users.get(person).is_some(), "{person} is known");
    }
    let dani = resources.users.get(super::DANI).expect("Dani is a member");
    assert_eq!(dani.nickname.as_deref(), Some("Dani"));
    let cecilia = papo_sdk_ui::person(resources, super::cast::CECILIA);
    assert!(cecilia.name_colour().is_some(), "role colours resolve");
    assert!(resources.server.is_some());
}

#[test]
fn every_pick_names_a_sample_message() {
    let showroom = showroom();
    let named = [
        picks::EVERYONE,
        picks::MENTION_OTHER,
        picks::OWN,
        picks::REPLY_TO_YOU,
        picks::MENTION_YOU,
        picks::REACTIONS,
        picks::LANDSCAPE,
        picks::ANIMATION,
        picks::VIDEO,
        picks::PICTURE_CARD,
    ];
    for id in named.into_iter().chain(picks::LANDING) {
        assert!(showroom.find(id).is_some(), "{id} is a sample message");
    }
}

#[test]
fn replies_resolve_to_their_originals_or_say_they_were_deleted() {
    let showroom = showroom();
    let (general, _) = showroom.find(picks::REPLY_TO_YOU).expect("held");
    let reply = |id: Uuid| {
        general
            .timeline
            .items
            .iter()
            .find_map(|item| match item.as_ref() {
                TimelineItem::Message {
                    id: current, reply, ..
                } if *current == id => reply.clone(),
                _ => None,
            })
    };
    assert!(matches!(
        reply(picks::REPLY_TO_YOU),
        Some(ReplyOriginal::Held { id, .. }) if id == picks::OWN
    ));
    assert!(matches!(
        reply(super::general::G08),
        Some(ReplyOriginal::Deleted)
    ));
}

#[test]
fn mentions_point_at_people_and_reactions_say_which_are_yours() {
    let showroom = showroom();
    let (general, _) = showroom.find(picks::MENTION_YOU).expect("held");
    let message = |id: Uuid| {
        general
            .timeline
            .items
            .iter()
            .find_map(|item| match item.as_ref() {
                TimelineItem::Message {
                    id: current,
                    message,
                    ..
                } if *current == id => Some(std::sync::Arc::clone(message)),
                _ => None,
            })
    };
    let mention = message(picks::MENTION_YOU).expect("held");
    let you = papo_sdk_ui::attention(&mention, None, super::DANI);
    assert!(you.mentions_you);
    let reactions = message(picks::REACTIONS).expect("held");
    assert_eq!(reactions.user_reactions.as_ref().map(Vec::len), Some(1));
}

#[test]
fn the_showroom_account_is_on_an_address_that_cannot_resolve() {
    assert!(is_sample(account()));
    let address = papo_sdk::ServerAddress::parse(super::ADDRESS).expect("parses");
    assert_eq!(account().server(), address.id());
    assert!(super::ADDRESS.ends_with(".invalid"));
}
