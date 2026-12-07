//! Native page commands recorded by the headless shell as distinct provider cards are visited.
use super::{calls, with_youtube};
use crate::link_cards::player::PlayerEvent;
use crate::message_media::received::{MediaAt, MediaSurface};
use crate::provider_players::PlayerKey;
use crate::shell::Shell;
use papo_sdk::Uuid;
use papo_sdk_ui::{PlayerProvider, TimelineItem};
use rune::Tx;
use std::sync::Arc;

#[test]
fn evicting_the_last_card_drops_the_page_origin() {
    visit(4);
}

#[test]
#[ignore = "component workload for provider source retention"]
fn unique_cards_release_their_page_origins() {
    for visited in [32, 2048] {
        visit(visited);
    }
}

fn visit(visited: usize) {
    let mut rt = with_youtube();
    rt.update(move |shell, tx| {
        exercise(shell, tx, visited);
    });
    let mut pages = std::collections::HashSet::new();
    let mut peak_pages = 0;
    let mut opened = 0;
    for call in calls() {
        let mut fields = call.split_whitespace();
        match fields.next() {
            Some("open") => {
                assert!(pages.insert(fields.next().unwrap().to_owned()));
                opened += 1;
                peak_pages = peak_pages.max(pages.len());
            }
            Some("close") => {
                assert!(pages.remove(fields.next().unwrap()));
            }
            _ => {}
        }
    }
    assert_eq!(opened, visited);
    assert_eq!(peak_pages, crate::provider_players::MAX_LIVE);
    assert!(pages.is_empty());
    #[expect(clippy::print_stderr, reason = "component benchmark")]
    {
        eprintln!("visited={visited} peak_open_page_commands={peak_pages}");
    }
}

fn exercise(shell: &mut Shell, tx: &mut Tx, visited: usize) {
    shell.players.settings.allow(PlayerProvider::YouTube);
    let open = shell.tabs.shown().unwrap();
    let (base, content) = open.message(super::message_id(3)).unwrap();
    let (base, content) = ((**base).clone(), Arc::clone(content));
    let mut at = MediaAt {
        account: open.key.account,
        channel: open.key.channel,
        message: Uuid::nil(),
        surface: MediaSurface::Timeline,
        index: 0,
    };
    for index in 0..visited {
        let mut message = base.clone();
        let id = Uuid::from_u128(50_000 + index as u128);
        message.id = Some(id.to_string());
        shell.tabs.shown_mut().unwrap().items.set(
            2,
            Arc::new(TimelineItem::Message {
                id,
                message: Arc::new(message),
                content: Arc::clone(&content),
                reply: None,
                pending: None,
            }),
        );
        at.message = id;
        let key = PlayerKey {
            account: at.account,
            channel: at.channel,
            message: id,
            embed: super::embed_id(),
        };
        shell.player_event(at, key, PlayerEvent::Play, tx);
        assert!(shell.players.store.page(key).is_some());
        assert!(shell.players.store.live_pages().len() <= crate::provider_players::MAX_LIVE);
    }
    // Local row eviction must not dispose of either admitted native page.
    shell.tabs.shown_mut().unwrap().items.remove(2);
    shell.players_drawn(&std::collections::HashSet::new());
    let pages = shell.players.store.live_pages().len();
    assert_eq!(pages, crate::provider_players::MAX_LIVE);
    let origins = shell.players.sources.len();
    let bytes = origins * size_of::<MediaAt>();
    let commands = shell.players.store.release_all();
    shell.run_player_commands(commands);
    shell.players_drawn(&std::collections::HashSet::new());
    assert_eq!(origins, pages);
    assert!(shell.players.sources.is_empty());
    assert_eq!(shell.players.store.live_pages(), []);
    #[expect(clippy::print_stderr, reason = "component benchmark")]
    {
        eprintln!(
            "visited={visited} live={pages} origins={origins} origin_payload_bytes={bytes} after_release=0"
        );
    }
}

#[test]
fn pressing_the_same_live_card_after_an_attachment_insert_updates_its_controls() {
    let mut rt = with_youtube();
    let key = super::player_key(&rt);
    super::play_once(&mut rt);
    let page = rt.state.players.store.page(key).unwrap();
    let at = rt.state.players.sources[&page].at;
    rt.update(move |shell, tx| {
        let open = shell.tabs.shown_mut().unwrap();
        let (message, content) = open.message(key.message).unwrap();
        let mut message = (**message).clone();
        message.attachments = Some(vec![papo_sdk::Attachment::default()]);
        let replacement = TimelineItem::Message {
            id: key.message,
            message: Arc::new(message),
            content: Arc::clone(content),
            reply: None,
            pending: None,
        };
        open.items.set(2, Arc::new(replacement));
        shell.play_player(MediaAt { index: 1, ..at }, tx);
    });
    assert_eq!(rt.state.players.store.page(key), Some(page));
    assert_eq!(rt.state.players.sources[&page].at.index, 1);
    assert_eq!(super::opened().len(), 1);
}
