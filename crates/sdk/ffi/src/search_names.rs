//! Existing SDK local metadata matching and Desktop-adopted filter choices for one captured draft.

use crate::search_draft::{FfiSearchDraft, FfiSearchKeyword};
use papo_sdk_ui::sdk;

/// Exact lightweight identities from the shared search-name matcher, in its original bounded order.
#[derive(Clone, uniffi::Record)]
pub struct FfiSearchNameMatches {
    /// Matching channel UUIDs. The native list resolves them to its original channel projections.
    pub channel_ids: Vec<String>,
    /// Matching person UUIDs. No profile or roster is fetched by this projection.
    pub user_ids: Vec<String>,
}

#[uniffi::export]
impl FfiSearchDraft {
    /// Matches local channel/person names using this draft's original resource image.
    /// Matching rules, order and the existing 100-result bounds belong to `SearchNames`.
    #[must_use]
    pub fn matching_names(&self, text: &str) -> FfiSearchNameMatches {
        let (channels, people) = sdk::SearchNames {
            resources: &self.resources,
        }
        .matching(text);
        FfiSearchNameMatches {
            channel_ids: channels.into_iter().map(|id| id.to_string()).collect(),
            user_ids: people.into_iter().map(|id| id.to_string()).collect(),
        }
    }

    /// Returns the existing Desktop filter choices for this draft's exact scope.
    /// Native clients supply localized labels, without recreating the offered-filter policy.
    #[must_use]
    pub fn offered_filters(&self) -> Vec<FfiSearchKeyword> {
        papo_sdk_ui::search_offered_filters(self.scope)
            .into_iter()
            .map(Into::into)
            .collect()
    }
}
