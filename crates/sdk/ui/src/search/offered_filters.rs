//! Filter choices adopted from Desktop's original search field; rendering and spelling stay native.

use papo_sdk::{SearchKeyword, SearchScope};

/// Filters offered by the existing search field, in its original order, with dates last.
/// A direct conversation has no channel filter and offers no mentions.
#[must_use]
pub fn search_offered_filters(scope: SearchScope) -> Vec<SearchKeyword> {
    let dates = [
        SearchKeyword::Before,
        SearchKeyword::After,
        SearchKeyword::During,
    ];
    let mut keywords = if matches!(scope, SearchScope::Direct { .. }) {
        vec![SearchKeyword::From, SearchKeyword::Has]
    } else {
        vec![
            SearchKeyword::From,
            SearchKeyword::In,
            SearchKeyword::Has,
            SearchKeyword::Mentions,
        ]
    };
    keywords.extend(dates);
    keywords
}

#[cfg(test)]
mod tests {
    use super::*;
    use papo_sdk::Uuid;

    #[test]
    fn original_scope_filter_order_keeps_dates_last_and_direct_people_scoped() {
        use SearchKeyword::{After, Before, During, From, Has, In, Mentions};
        let server = vec![From, In, Has, Mentions, Before, After, During];
        assert_eq!(search_offered_filters(SearchScope::Server), server);
        assert_eq!(
            search_offered_filters(SearchScope::Channel(Uuid::nil())),
            server
        );
        assert_eq!(
            search_offered_filters(SearchScope::Direct {
                channel: Uuid::nil(),
                account_user: Uuid::from_u128(1),
            }),
            vec![From, Has, Before, After, During]
        );
    }
}
