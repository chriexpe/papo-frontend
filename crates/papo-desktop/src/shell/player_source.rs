//! The history subscription a live provider page owns. Window eviction and source
//! deletion have different meanings for an already open page.

use std::sync::Arc;

use papo_sdk::DetachedMessageSource;
use papo_sdk::{Message, MessageKey};
use papo_sdk_ui::{LinkPreview, ProviderPlayer};
use tokio::sync::oneshot;

use super::Shell;
use crate::link_cards::{attachment_count, player_of};
use crate::message_media::received::{MediaAt, MediaSurface};
use crate::provider_players::PlayerKey;
use crate::web_view::PageId;

/// Last admitted viewer content, retained only for the lifetime of the native page.
pub(super) struct Source {
    pub(super) message: Arc<Message>,
    pub(super) preview: LinkPreview,
    _stop: oneshot::Sender<()>,
}

enum Origin {
    Timeline(papo_sdk_ui::Timeline),
    Search(DetachedMessageSource),
}

impl Origin {
    async fn observe(
        self,
        message: Arc<Message>,
        identity: MessageKey,
    ) -> Result<papo_sdk::HistoryMessageObserver, papo_sdk::HistoryError> {
        match self {
            Self::Timeline(window) => window.observe_message(message).await,
            Self::Search(source) => {
                source
                    .history()
                    .await?
                    .observe_message(identity, Some(message))
                    .await
            }
        }
    }
}

impl Shell {
    pub(super) fn watch_player_source(
        &mut self,
        key: PlayerKey,
        page: PageId,
        player: &ProviderPlayer,
    ) -> bool {
        let Some(at) = self.players.ats.get(&key).copied() else {
            return false;
        };
        let Some(message) = self.message_at(at) else {
            return false;
        };
        let Some(preview) = self.preview_at(at) else {
            return false;
        };
        if player_of(at, &preview) != Some((key, player)) {
            return false;
        }
        let Ok(identity) = MessageKey::from_message(&message) else {
            return false;
        };
        let observer = if let Some(sdk) = &self.sdk
            && !crate::showroom::is_sample(key.account)
        {
            let origin = if at.surface == MediaSurface::Search {
                self.search
                    .as_ref()
                    .filter(|s| s.account == key.account)
                    .and_then(|s| s.hydrated.source(key.message))
                    .map(Origin::Search)
            } else {
                self.tabs
                    .shown()
                    .filter(|open| {
                        open.key.account == key.account && open.key.channel == key.channel
                    })
                    .and_then(crate::timeline::OpenTimeline::handle)
                    .cloned()
                    .map(Origin::Timeline)
            };
            let Some(origin) = origin else {
                return false;
            };
            Some((sdk.clone(), origin))
        } else {
            None
        };
        let (stop, stopped) = oneshot::channel();
        self.players.sources.insert(
            page,
            Source {
                message: message.clone(),
                preview,
                _stop: stop,
            },
        );
        let Some((sdk, origin)) = observer else {
            return true;
        };
        let player = player.clone();
        sdk.watch(move |_, updates| async move {
            let watching = async {
                let mut messages = match origin.observe(message, identity).await {
                    Ok(messages) => messages,
                    Err(papo_sdk::HistoryError::Closed(_)) => {
                        updates.send(move |shell| shell.player_source_lost(key, page));
                        return;
                    }
                    Err(_) => {
                        updates.send_tx(move |shell, tx| {
                            shell.web_event(
                                crate::web_view::WebEvent::Page(
                                    page,
                                    crate::web_view::PageEvent::Failed,
                                ),
                                tx,
                            )
                        });
                        return;
                    }
                };
                while let Some(message) = messages.next_message().await {
                    let previews = papo_sdk_ui::link_previews(&message);
                    let Some((index, preview)) = previews
                        .into_iter()
                        .enumerate()
                        .find(|(_, preview)| player_of(at, preview) == Some((key, &player)))
                    else {
                        break;
                    };
                    let index = attachment_count(&message) + index;
                    updates.send(move |shell| {
                        let Some(source) = shell.players.sources.get_mut(&page) else {
                            return false;
                        };
                        source.message = message;
                        source.preview = preview;
                        shell.players.ats.insert(key, MediaAt { index, ..at });
                        shell.players.store.viewer() == Some(key)
                    });
                }
                updates.send(move |shell| shell.player_source_lost(key, page));
            };
            tokio::select! { biased; _ = stopped => {}, () = watching => {} }
        });
        true
    }

    pub(super) fn player_source_lost(&mut self, key: PlayerKey, page: PageId) -> bool {
        if self.players.store.page(key) != Some(page) {
            return false;
        }
        let commands = self.players.store.close(key);
        self.run_player_commands(commands);
        self.players.ats.remove(&key);
        self.players.rects.remove(&key);
        self.sync_seen_channel();
        true
    }
}
