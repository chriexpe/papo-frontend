//! A server that comes back with the same message ids at other times (restored from a backup,
//! or reset) no longer breaks a channel whose history this device cached: the first page
//! replaces the channel's cache and the channel opens with the server's version.

use papo_api::HistoryOrder;
use papo_sdk::Message;

use super::{AT, CHANNEL, Fixture, Result, channel, config, disconnect, online, query, signed_in};

#[test]
fn a_cache_the_server_contradicts_is_replaced_by_the_servers_history() -> Result {
    let fixture = Fixture::new(config(5))?;
    fixture.run(async {
        let session = signed_in(&fixture, "server-reset").await?;
        let history = session.history(channel()).await?;
        let cached = history.page(query(HistoryOrder::Desc)).await?.messages;
        assert_eq!(cached.len(), 5);

        // While this device is away, the server loses the messages and gets them back with the
        // same ids an hour later; no event tells the device.
        disconnect(&fixture, &session).await?;
        let later = "2026-01-01T02:00:00.123456+01:00";
        assert_ne!(later, AT);
        let mut restored = Vec::new();
        for message in &cached {
            let id = message.id.clone().ok_or("message without id")?;
            assert!(fixture.server().delete_message(&id).await?);
            restored.push(Message {
                id: Some(id),
                channel_id: Some(CHANNEL.into()),
                author_id: message.author_id.clone(),
                content: message.content.clone(),
                created_at: Some(later.into()),
                ..Message::default()
            });
        }
        fixture.server().seed_messages(CHANNEL, restored).await?;
        fixture.server().set_gateway_accepting(true).await;
        session.reconnect()?;
        online(&session).await?;

        let served = history.page(query(HistoryOrder::Desc)).await?.messages;
        assert_eq!(served.len(), 5);
        assert!(
            served
                .iter()
                .all(|message| message.created_at.as_deref() == Some(later))
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
