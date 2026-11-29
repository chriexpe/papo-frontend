//! The server icon comes from the server metadata each connection reads: no separate download,
//! and an answer stating no icon lets the held one go and announces it.

use super::*;
use base64::Engine;
use papo_api::wire::Server;

fn server(icon: Option<&[u8]>) -> Server {
    Server {
        id: Some("00000000-0000-4000-8000-000000000000".into()),
        name: Some("Icons".into()),
        public: Some(true),
        icon_blob: icon.map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes)),
        icon_format: Some(if icon.is_some() { "png" } else { "" }.into()),
        ..Server::default()
    }
}

#[test]
fn the_connection_keeps_the_icon_and_lets_a_removed_one_go() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        f.server().set_server_info(server(Some(b"icon"))).await;
        let (session, _) = accounts(&f).await?;
        let icon = MediaSource::ServerIcon;
        assert_eq!(
            &*session.media().fetch(icon.clone()).await?.value.bytes,
            b"icon"
        );
        let mut changes = session.media().changes();
        changes.borrow_and_update();
        f.server().set_server_info(server(None)).await;
        session.reconnect()?;
        changes.changed().await?;
        assert!(matches!(
            session.media().fetch(icon).await,
            Err(MediaError::Unavailable)
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_reconnect_with_the_same_icon_announces_nothing() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        f.server().set_server_info(server(Some(b"icon"))).await;
        let (session, _) = accounts(&f).await?;
        session.media().fetch(MediaSource::ServerIcon).await?;
        let changes = session.media().changes();
        let before = session.subscribe_connection().borrow().generation;
        session.reconnect()?;
        // Online on the new connection: its server read, and the icon it kept, are done.
        let mut status = session.subscribe_connection();
        fixture::wait_for(&mut status, |status| {
            status.state == papo_sdk::ConnectionState::Online && status.generation != before
        })
        .await?;
        assert!(
            !changes.has_changed()?,
            "the same icon again changes nothing"
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
