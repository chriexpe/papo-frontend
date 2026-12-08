//! In-memory timezone rules for shared date projection, without calling Kotlin on SDK workers.

use std::sync::Arc;

use papo_sdk_ui::{TimelineConfig, UtcOffset, UtcOffsetProvider};

use crate::history_records::FfiTimelineError;

/// The host selects its timezone; the SDK receives a pure, nonblocking offset provider.
/// IANA rules include historical transitions and recurring future daylight-saving rules.
/// Android's system database is preferred, with a bundled database on hosts without one.
#[derive(Clone, uniffi::Enum)]
pub enum FfiTimeZone {
    /// Use the named timezone's historical and recurring offset rules.
    Iana {
        /// Exact IANA timezone identifier selected by the native host.
        name: String,
    },
    /// Use one explicitly selected fixed offset at every representable instant.
    Fixed {
        /// Signed seconds east of UTC, validated by the shared offset type.
        seconds_east: i32,
    },
}

impl FfiTimeZone {
    pub(crate) fn into_provider(self) -> Result<Arc<dyn UtcOffsetProvider>, FfiTimelineError> {
        match self {
            Self::Fixed { seconds_east } => {
                let offset = UtcOffset::from_seconds_east(seconds_east)
                    .ok_or(FfiTimelineError::InvalidInput)?;
                Ok(Arc::new(move |_| offset))
            }
            Self::Iana { name } => {
                let zone =
                    jiff::tz::TimeZone::get(&name).map_err(|_| FfiTimelineError::InvalidInput)?;
                if zone.is_unknown() {
                    return Err(FfiTimelineError::InvalidInput);
                }
                Ok(Arc::new(Zone(zone)))
            }
        }
    }
}

struct Zone(jiff::tz::TimeZone);

impl UtcOffsetProvider for Zone {
    // Kept for the compatible total-provider method. All shared timeline/search projection
    // calls checked_offset_at, so no out-of-range instant is presented using this fallback.
    fn offset_at(&self, created_at_us: i64) -> UtcOffset {
        self.checked_offset_at(created_at_us).unwrap_or_default()
    }

    fn checked_offset_at(&self, created_at_us: i64) -> Option<UtcOffset> {
        let timestamp = jiff::Timestamp::from_microsecond(created_at_us).ok()?;
        UtcOffset::from_seconds_east(self.0.to_offset(timestamp).seconds())
    }
}

/// Bounded timeline paging, observer capacity and native-selected timezone policy.
#[derive(Clone, uniffi::Record)]
pub struct FfiTimelineConfig {
    /// Requested messages per backend page, from 1 through 100.
    pub page_size: u8,
    /// Maximum queued shared publications per subscriber, from 1 through 1,024.
    pub subscriber_capacity: u32,
    /// Pure shared date-grouping rules captured when this window opens.
    pub time_zone: FfiTimeZone,
}

impl TryFrom<FfiTimelineConfig> for TimelineConfig {
    type Error = FfiTimelineError;

    fn try_from(value: FfiTimelineConfig) -> Result<Self, Self::Error> {
        if !(1..=100).contains(&value.page_size) || !(1..=1024).contains(&value.subscriber_capacity)
        {
            return Err(FfiTimelineError::InvalidInput);
        }
        Ok(Self {
            page_size: value.page_size,
            subscriber_capacity: value.subscriber_capacity as usize,
            offset_provider: value.time_zone.into_provider()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn historical_and_recurring_rules_are_not_a_finite_transition_table() {
        let zone = FfiTimeZone::Iana {
            name: "America/New_York".into(),
        }
        .into_provider()
        .unwrap();
        for (instant, seconds) in [
            ("2026-01-15T12:00:00Z", -18_000),
            ("2026-07-15T12:00:00Z", -14_400),
            ("2400-07-15T12:00:00Z", -14_400),
        ] {
            let timestamp: jiff::Timestamp = instant.parse().unwrap();
            assert_eq!(
                zone.checked_offset_at(timestamp.as_microsecond())
                    .unwrap()
                    .seconds_east(),
                seconds
            );
        }
        assert!(zone.checked_offset_at(i64::MAX).is_none());
    }
}
