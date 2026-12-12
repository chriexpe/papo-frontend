//! Desktop's cache action clears each admitted account without discarding native prepared input.

use std::{collections::BTreeSet, io::Read};

use papo_sdk::{MediaError, MediaSource, RegisterRequest, Uuid};
use papo_test_server::EncodedMedia;

use super::support::{Fixture, Result, login, online, password};

#[test]
fn clear_signed_in_caches_retires_both_accounts_refs_and_preserves_prepared_input() -> Result {
    let fixture = Fixture::new(0, vec![])?;
    fixture.run(async {
        let first = fixture.signed_in("cache-first").await?;
        let auth = fixture.client().handle().auth(first.account().server())?;
        auth.register(RegisterRequest {
            username: "cache-second".into(),
            password: password(),
        })
        .await?;
        let second = login(&auth, "cache-second").await?;
        online(&second).await?;
        let source = MediaSource::Attachment(Uuid::from_u128(0xCA_C4_E0));
        fixture
            .server()
            .set_encoded_media(EncodedMedia {
                path: format!("/attachments/{}", Uuid::from_u128(0xCA_C4_E0)),
                bytes: vec![23; 8193],
                users: BTreeSet::from([
                    first.account().user().to_string(),
                    second.account().user().to_string(),
                ]),
                etag: None,
                status: 200,
                content_range: None,
                ranges: false,
            })
            .await?;
        first.media().fetch(source.clone()).await?;
        second.media().fetch(source.clone()).await?;
        assert!(first.media().cached(source.clone()).await.is_ok());
        assert!(second.media().cached(source.clone()).await.is_ok());
        let prepared = first
            .outgoing()
            .stage_attachment(std::io::Cursor::new(vec![41; 4097]))
            .await?;

        assert!(papo_sdk_ui::clear_signed_in_media_cache(&fixture.client().handle()).await?);

        for session in [&first, &second] {
            assert!(matches!(
                session.media().cached(source.clone()).await,
                Err(MediaError::Unavailable)
            ));
        }
        let mut bytes = Vec::new();
        first
            .outgoing()
            .open_staged(&prepared)
            .await?
            .read_to_end(&mut bytes)?;
        assert_eq!(bytes, vec![41; 4097]);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
