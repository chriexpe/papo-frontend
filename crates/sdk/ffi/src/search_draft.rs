//! Shared search grammar, locale dates and completion, with UTF-16 presentation coordinates.
use crate::{
    error::FfiError,
    identity::parse_uuid,
    text_range::{FfiTextRange, byte_caret},
};
use chrono::Datelike;
use papo_sdk_ui as ui;
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// Native date-entry order used by the shared grammar.
#[derive(Clone, uniffi::Enum)]
pub enum FfiDateOrder {
    /// Interpret ambiguous numeric dates with the day before the month.
    DayFirst,
    /// Interpret ambiguous numeric dates with the month before the day.
    MonthFirst,
}
/// Relative date vocabulary understood by the shared grammar.
#[derive(Clone, uniffi::Enum)]
pub enum FfiDateWords {
    /// Shared English relative-date vocabulary.
    English,
    /// Shared Portuguese relative-date vocabulary.
    Portuguese,
}
/// Native calendar inputs for the shared search date grammar.
#[derive(Clone, uniffi::Record)]
pub struct FfiSearchCalendar {
    /// Current native local day in YYYY-MM-DD form, within years 1…9999.
    pub today: String,
    /// Native date-entry ordering preference.
    pub order: FfiDateOrder,
    /// Language used for relative date words.
    pub words: FfiDateWords,
}
impl TryFrom<FfiSearchCalendar> for sdk::SearchCalendar {
    type Error = FfiError;
    fn try_from(value: FfiSearchCalendar) -> Result<Self, Self::Error> {
        let today = chrono::NaiveDate::parse_from_str(&value.today, "%Y-%m-%d")
            .map_err(|_| FfiError::InvalidInput)?;
        if !(1..=9999).contains(&today.year()) {
            return Err(FfiError::InvalidInput);
        }
        Ok(Self {
            today,
            order: match value.order {
                FfiDateOrder::DayFirst => sdk::DateOrder::DayFirst,
                FfiDateOrder::MonthFirst => sdk::DateOrder::MonthFirst,
            },
            words: match value.words {
                FfiDateWords::English => sdk::DateWords::English,
                FfiDateWords::Portuguese => sdk::DateWords::Portuguese,
            },
        })
    }
}
/// Explicit search context; direct scopes bind the current account user.
#[derive(Clone, uniffi::Enum)]
pub enum FfiSearchScope {
    /// Search the current account's admitted server context.
    Server,
    /// Search one server channel.
    Channel {
        /// Exact backend channel UUID.
        channel_id: String,
    },
    /// Search one direct conversation using the current account's participant identity.
    Direct {
        /// Exact backend direct-conversation UUID.
        channel_id: String,
    },
}
impl FfiSearchScope {
    pub(crate) fn scope(self, account_user: sdk::Uuid) -> Result<sdk::SearchScope, FfiError> {
        Ok(match self {
            Self::Server => sdk::SearchScope::Server,
            Self::Channel { channel_id } => sdk::SearchScope::Channel(parse_uuid(&channel_id)?),
            Self::Direct { channel_id } => sdk::SearchScope::Direct {
                channel: parse_uuid(&channel_id)?,
                account_user,
            },
        })
    }
}
/// Canonical shared search filter keyword.
#[derive(Clone, uniffi::Enum)]
pub enum FfiSearchKeyword {
    /// Filter by message author.
    From,
    /// Filter by conversation.
    In,
    /// Filter by supported message contents, such as links or files.
    Has,
    /// Filter by a mentioned person.
    Mentions,
    /// Filter to the shared interval before a calendar date.
    Before,
    /// Filter to the shared interval after a calendar date.
    After,
    /// Filter to a calendar day, month or year.
    During,
}
impl From<sdk::SearchKeyword> for FfiSearchKeyword {
    fn from(value: sdk::SearchKeyword) -> Self {
        match value {
            sdk::SearchKeyword::From => Self::From,
            sdk::SearchKeyword::In => Self::In,
            sdk::SearchKeyword::Has => Self::Has,
            sdk::SearchKeyword::Mentions => Self::Mentions,
            sdk::SearchKeyword::Before => Self::Before,
            sdk::SearchKeyword::After => Self::After,
            sdk::SearchKeyword::During => Self::During,
        }
    }
}
/// Resolved shared calendar day, month or year.
#[derive(Clone, uniffi::Enum)]
pub enum FfiSearchDate {
    /// One resolved local calendar day.
    Day {
        /// Canonical date in YYYY-MM-DD form.
        day: String,
    },
    /// One resolved local calendar month.
    Month {
        /// Calendar year.
        year: i32,
        /// Calendar month from 1 through 12.
        month: u32,
    },
    /// One resolved local calendar year.
    Year {
        /// Calendar year.
        year: i32,
    },
}
impl From<sdk::SearchDate> for FfiSearchDate {
    fn from(value: sdk::SearchDate) -> Self {
        match value {
            sdk::SearchDate::Day(day) => Self::Day {
                day: day.to_string(),
            },
            sdk::SearchDate::Month { year, month } => Self::Month { year, month },
            sdk::SearchDate::Year(year) => Self::Year { year },
        }
    }
}
/// Typed filter resolution, retaining incomplete and ambiguous evidence.
#[derive(Clone, uniffi::Enum)]
pub enum FfiSearchValue {
    /// The filter keyword has no supplied value yet.
    Empty,
    /// An unambiguous admitted person identity.
    Person {
        /// Exact backend person UUID.
        user_id: String,
    },
    /// An unambiguous admitted channel identity.
    Channel {
        /// Exact backend channel UUID.
        channel_id: String,
    },
    /// The shared has-link filter value.
    Link,
    /// The shared has-file filter value.
    File,
    /// A date expression resolved using the supplied calendar and vocabulary.
    Date {
        /// Resolved local calendar interval.
        date: FfiSearchDate,
    },
    /// Multiple admitted identities match the supplied display text.
    Ambiguous {
        /// Candidate UUIDs, preserving the shared resolver's order.
        ids: Vec<String>,
    },
    /// The supplied value cannot be resolved by the shared grammar.
    Unknown,
    /// Required resource evidence is unavailable; absence is not a resolved empty value.
    Unavailable,
}
impl From<&sdk::FilterValue> for FfiSearchValue {
    fn from(value: &sdk::FilterValue) -> Self {
        match value {
            sdk::FilterValue::Empty => Self::Empty,
            sdk::FilterValue::Person(id) => Self::Person {
                user_id: id.to_string(),
            },
            sdk::FilterValue::Channel(id) => Self::Channel {
                channel_id: id.to_string(),
            },
            sdk::FilterValue::Has(sdk::HasKind::Link) => Self::Link,
            sdk::FilterValue::Has(sdk::HasKind::File) => Self::File,
            sdk::FilterValue::Date(date) => Self::Date {
                date: (*date).into(),
            },
            sdk::FilterValue::Ambiguous(ids) => Self::Ambiguous {
                ids: ids.iter().map(ToString::to_string).collect(),
            },
            sdk::FilterValue::Unknown => Self::Unknown,
            sdk::FilterValue::Unavailable => Self::Unavailable,
        }
    }
}
/// Shared draft problem that prevents request admission.
#[derive(Clone, uniffi::Enum)]
pub enum FfiSearchProblem {
    /// No effective search words or filters were provided.
    Empty,
    /// A quoted search term has no closing quote.
    UnclosedQuote,
    /// A filter still has an unresolved value.
    Unresolved {
        /// Zero-based position in the draft's ordered filter list.
        index: u64,
    },
    /// A filter repeats a keyword whose repetition is not admitted.
    Repeated {
        /// Zero-based position of the rejected repeated filter.
        index: u64,
    },
    /// The draft exceeds the shared search-length limit.
    TooLong,
    /// Combined date filters contain no calendar days.
    NoDays,
}
impl From<&sdk::SearchProblem> for FfiSearchProblem {
    fn from(value: &sdk::SearchProblem) -> Self {
        match value {
            sdk::SearchProblem::Empty => Self::Empty,
            sdk::SearchProblem::UnclosedQuote => Self::UnclosedQuote,
            sdk::SearchProblem::Unresolved(index) => Self::Unresolved {
                index: *index as u64,
            },
            sdk::SearchProblem::Repeated(index) => Self::Repeated {
                index: *index as u64,
            },
            sdk::SearchProblem::TooLong => Self::TooLong,
            sdk::SearchProblem::NoDays => Self::NoDays,
        }
    }
}
/// One shared parsed filter with native UTF-16 coordinates.
#[derive(Clone, uniffi::Record)]
pub struct FfiSearchFilter {
    /// Canonical shared filter keyword.
    pub keyword: FfiSearchKeyword,
    /// UTF-16 span of the keyword in the original draft.
    pub keyword_range: FfiTextRange,
    /// UTF-16 span of the original filter value.
    pub value_range: FfiTextRange,
    /// Original filter text, preserved for editing.
    pub value: String,
    /// Typed resolution evidence, including ambiguity and unavailability.
    pub resolved: FfiSearchValue,
}
/// One parsed draft image; unresolved filters remain visibly unresolved.
#[derive(Clone, uniffi::Record)]
pub struct FfiSearchDraftView {
    /// Shared parsed filters in source order.
    pub filters: Vec<FfiSearchFilter>,
    /// UTF-16 ranges of ordinary search words.
    pub words: Vec<FfiTextRange>,
    /// Typed reason the shared draft cannot yet become a request.
    pub problem: Option<FfiSearchProblem>,
}
/// A shared resolved filter suggestion and its canonical text binding.
#[derive(Clone, uniffi::Record)]
pub struct FfiSearchSuggestion {
    /// Concrete shared suggestion value.
    pub value: FfiSearchValue,
    /// Display label when the backend supplied one.
    pub name: Option<String>,
    /// Optional username for disambiguation.
    pub username: Option<String>,
    /// Shared canonical replacement text; native code does not recreate grammar.
    pub binding: String,
}
impl From<ui::SearchSuggestion> for FfiSearchSuggestion {
    fn from(value: ui::SearchSuggestion) -> Self {
        Self {
            value: match value.value {
                ui::SuggestedValue::Person(id) => FfiSearchValue::Person {
                    user_id: id.to_string(),
                },
                ui::SuggestedValue::Channel(id) => FfiSearchValue::Channel {
                    channel_id: id.to_string(),
                },
                ui::SuggestedValue::Has(sdk::HasKind::Link) => FfiSearchValue::Link,
                ui::SuggestedValue::Has(sdk::HasKind::File) => FfiSearchValue::File,
            },
            name: value.name,
            username: value.username,
            binding: value.binding,
        }
    }
}
/// A shared relative or calendar-date suggestion.
#[derive(Clone, uniffi::Record)]
pub struct FfiSearchDateSuggestion {
    /// Resolved calendar interval.
    pub date: FfiSearchDate,
    /// Shared canonical replacement text.
    pub binding: String,
}

/// Parsed text belongs to its exact search surface; it cannot be forged from foreign resolved IDs.
#[derive(uniffi::Object)]
pub struct FfiSearchDraft {
    pub(crate) owner: Arc<()>,
    pub(crate) raw: String,
    pub(crate) inner: sdk::SearchDraft,
    pub(crate) resources: Arc<sdk::ResourceSnapshot>,
    pub(crate) scope: sdk::SearchScope,
    pub(crate) calendar: sdk::SearchCalendar,
}
#[uniffi::export]
impl FfiSearchDraft {
    /// Returns one coherent image of this shared projection.
    pub fn snapshot(&self) -> FfiSearchDraftView {
        FfiSearchDraftView {
            filters: self
                .inner
                .filters
                .iter()
                .map(|value| FfiSearchFilter {
                    keyword: value.keyword.into(),
                    keyword_range: FfiTextRange::from_bytes(&self.raw, &value.keyword_range),
                    value_range: FfiTextRange::from_bytes(&self.raw, &value.value_range),
                    value: value.value.clone(),
                    resolved: (&value.resolved).into(),
                })
                .collect(),
            words: self
                .inner
                .words
                .iter()
                .map(|range| FfiTextRange::from_bytes(&self.raw, range))
                .collect(),
            problem: self.inner.query().err().map(Into::into),
        }
    }
    /// Returns shared candidates for the filter at this native UTF-16 caret.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` if the caret does not fit this exact draft's text.
    pub fn suggestions(&self, caret_utf16: u64) -> Result<Vec<FfiSearchSuggestion>, FfiError> {
        let Some(filter) = self.inner.filter_at(byte_caret(&self.raw, caret_utf16)?) else {
            return Ok(Vec::new());
        };
        let values = if let sdk::FilterValue::Ambiguous(ids) = &filter.resolved {
            ui::search_candidates(&self.resources, filter.keyword, ids, self.scope)
        } else {
            ui::search_suggestions(&self.resources, filter.keyword, &filter.value, self.scope)
        };
        Ok(values.into_iter().map(Into::into).collect())
    }
    /// Returns shared calendar suggestions for the date filter at this caret.
    ///
    /// # Errors
    /// Returns `FfiError::InvalidInput` if the caret does not fit this exact draft's text.
    pub fn date_suggestions(
        &self,
        caret_utf16: u64,
    ) -> Result<Vec<FfiSearchDateSuggestion>, FfiError> {
        let Some(filter) = self.inner.filter_at(byte_caret(&self.raw, caret_utf16)?) else {
            return Ok(Vec::new());
        };
        if !filter.keyword.takes_date() {
            return Ok(Vec::new());
        }
        Ok(ui::search_date_suggestions(&filter.value, self.calendar)
            .into_iter()
            .map(|value| FfiSearchDateSuggestion {
                date: value.date.into(),
                binding: value.binding,
            })
            .collect())
    }
}
