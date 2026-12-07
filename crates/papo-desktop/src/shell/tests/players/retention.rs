//! Native page commands recorded by the headless shell as distinct provider cards are visited.
use super::{calls, with_youtube};
use crate::link_cards::player::PlayerEvent;
use crate::message_media::received::{MediaAt, MediaSurface};
use crate::provider_players::PlayerKey;
use papo_sdk::Uuid;
use papo_sdk_ui::{PlayerProvider, TimelineItem};
use std::sync::Arc;

#[test]
#[ignore = "component workload for provider source retention"]
fn unique_cards_release_their_page_origins() {
    for visited in [32, 2048] {
        let mut rt = with_youtube();
        rt.update(move |shell, tx| {
            shell.players.settings.allow(PlayerProvider::YouTube);
            let open = shell.tabs.shown().unwrap();
            let (base, content) = open.message(super::message_id(3)).unwrap();
            let (base, content) = ((**base).clone(), Arc::clone(content));
            let mut at = MediaAt {
                account: open.key.account, channel: open.key.channel, message: Uuid::nil(),
                surface: MediaSurface::Timeline, index: 0,
            };
            let mut last = None;
            for index in 0..visited {
                let mut message = base.clone();
                let id = Uuid::from_u128(50_000 + index);
                message.id = Some(id.to_string());
                shell.tabs.shown_mut().unwrap().items.set(2, Arc::new(TimelineItem::Message {
                    id, message: Arc::new(message), content: Arc::clone(&content), reply: None, pending: None,
                }));
                at.message = id;
                let key = PlayerKey { account: at.account, channel: at.channel, message: id, embed: super::embed_id() };
                shell.player_event(at, key, PlayerEvent::Play, tx);
                assert!(shell.players.store.page(key).is_some());
                assert!(shell.players.store.live_pages().len() <= crate::provider_players::MAX_LIVE);
                last = Some(key);
            }
            let pages = shell.players.store.live_pages().len();
            let origins = shell.players.ats.len();
            let bytes = origins * size_of::<(PlayerKey, MediaAt)>();
            let commands = shell.players.store.release_all();
            shell.run_player_commands(commands);
            shell.players_drawn(&std::collections::HashSet::new());
            assert!(shell.players.sources.is_empty());
            assert_eq!(shell.players.store.page(last.unwrap()), None);
            let remaining = shell.players.ats.len();
            #[expect(clippy::print_stderr, reason = "manual component benchmark")]
            { eprintln!("visited={visited} live={pages} origins={origins} origin_payload_bytes={bytes} after_release={remaining}"); }
        });
        assert_eq!(
            calls()
                .iter()
                .filter(|call| call.starts_with("open "))
                .count(),
            usize::try_from(visited).unwrap()
        );
        assert_eq!(
            calls()
                .iter()
                .filter(|call| call.starts_with("close "))
                .count(),
            usize::try_from(visited).unwrap()
        );
    }
}
