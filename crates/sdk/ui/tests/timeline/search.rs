//! Search surface replacement, lifecycle closure and detached navigation alongside canonical timelines.
use super::support::{Fixture, Result, channel};
use papo_sdk::{SearchQuery, Uuid};
use papo_sdk_ui::{SearchPageRefused, SearchResults, SearchService, SearchUpdate};
use std::sync::Arc;

#[test]
fn search_surface_cancels_old_query_and_invalidates_idle_pages_on_reconnect_and_logout() -> Result {
    let fixture = Fixture::new(0, vec![])?;
    fixture.run(async {
        let session = fixture.signed_in("search-ui").await?;
        let payload = serde_json::json!({
            "type": "message",
            "id": Uuid::from_u128(1).to_string(),
            "channel_id": channel().to_string(),
            "created_at": "2026-01-01T00:00:00Z"
        });
        let row = serde_json::from_value(payload)?;
        fixture
            .server()
            .set_search_results(session.account().user(), vec![row])
            .await?;
        let service = Arc::new(SearchService::new(session.clone()));
        let mut subscription = service.subscribe();
        let mut hold = fixture.server().hold_next_rest("POST", "/search").await?;
        let copy = Arc::clone(&service);
        let pending = tokio::spawn(async move {
            copy.search(SearchQuery {
                channel: Some(channel()),
                ..SearchQuery::default()
            })
            .await
        });
        hold.wait_started().await?;
        let page = service
            .search(SearchQuery {
                contains_attachment: Some(false),
                ..SearchQuery::default()
            })
            .await?;
        assert_eq!(page.hits.len(), 1);
        assert!(pending.await?.is_err());
        hold.release();
        assert!(matches!(subscription.current(), SearchUpdate::Ready(_)));
        let target = service.target(&page.hits[0])?;
        assert_eq!(target.channel, channel());
        session.reconnect()?;
        assert!(matches!(subscription.current(), SearchUpdate::Idle));
        assert!(service.target(&page.hits[0]).is_err());
        session.auth().logout().await?;
        assert!(matches!(subscription.next().await, SearchUpdate::Closed));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}

#[test]
fn real_pages_continue_the_shared_results_once_and_in_order() -> Result {
    let fixture = Fixture::new(0, vec![])?;
    fixture.run(async {
        let session = fixture.signed_in("search-pages").await?;
        let rows = (0..150_u32)
            .map(|n| {
                serde_json::from_value(serde_json::json!({
                    "type": "message",
                    "id": Uuid::from_u128(u128::from(n) + 1).to_string(),
                    "channel_id": channel().to_string(),
                    "created_at": format!("2026-01-01T00:{:02}:{:02}Z", n / 60, n % 60)
                }))
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        fixture
            .server()
            .set_search_results(session.account().user(), rows)
            .await?;
        let service = SearchService::new(session.clone());
        let query = SearchQuery {
            channel: Some(channel()),
            ..SearchQuery::default()
        };
        let first = service.search(query.clone()).await?;
        let mut results = SearchResults::first(&first);
        assert_eq!(results.items().len(), 100);
        let cursor = results.next().cloned().ok_or("a second page")?;
        let second = service.page(cursor.clone()).await?;
        // A page asked with any cursor but the results' next does not continue them.
        let elsewhere = papo_sdk::SearchCursor {
            id: Uuid::from_u128(1).to_string(),
            ..cursor.clone()
        };
        assert_eq!(
            results.append_after(&elsewhere, &second),
            Err(SearchPageRefused::NotNext)
        );
        results.append_after(&cursor, &second)?;
        assert_eq!(results.items().len(), 150);
        assert_eq!(
            results.append_after(&cursor, &second),
            Err(SearchPageRefused::Exhausted)
        );
        // A page from after a reconnect belongs to another generation.
        let mut before = SearchResults::first(&first);
        session.reconnect()?;
        let replacement = service.search(query).await?;
        assert_eq!(
            before.append_after(&cursor, &replacement),
            Err(SearchPageRefused::NotNext)
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    fixture.finish()
}
