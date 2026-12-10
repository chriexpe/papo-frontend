//! Desktop's existing webhook endpoint presentation; credential ownership and dispatch stay separate.

use papo_sdk::Uuid;

/// Where a webhook posts messages on its admitted server, preserving the server's base path.
#[must_use]
pub fn webhook_post_url(server_url: &str, webhook: Uuid) -> String {
    format!(
        "{}/webhooks/{webhook}/messages",
        server_url.trim_end_matches('/')
    )
}

#[cfg(test)]
mod tests {
    use super::webhook_post_url;
    use papo_sdk::Uuid;

    #[test]
    fn an_admitted_server_prefix_is_not_discarded_by_endpoint_presentation() {
        let id = Uuid::from_u128(7);
        assert_eq!(
            webhook_post_url("https://example.invalid/prefix/", id),
            format!("https://example.invalid/prefix/webhooks/{id}/messages")
        );
    }
}
