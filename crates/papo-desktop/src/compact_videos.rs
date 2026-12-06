//! Compact videos (Settings › Conversations › Media; Christian, 2026-12-06): what an attached
//! video carries by default. Off sends it as it is; Keep quality compacts it when that saves a
//! fifth at its own resolution and frame rate; Smaller file lowers the frame rate first, then
//! the quality and resolution, as the message needs. Owns the value, its saved form and the
//! size it gives a new tile; the SDK's plan does the rest. Drafts keep each tile's own choice.

use papo_sdk::SizeChoice;

/// What an attached video carries by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CompactVideos {
    /// Sent as it is.
    #[default]
    Off,
    /// Compacted at its own resolution and frame rate, when large and worth it.
    KeepQuality,
    /// Made smaller: frame rate first, then quality and resolution.
    Smaller,
}

impl CompactVideos {
    /// Every choice, in the menu's order.
    pub(crate) const ALL: [CompactVideos; 3] = [
        CompactVideos::Off,
        CompactVideos::KeepQuality,
        CompactVideos::Smaller,
    ];

    /// How it is saved.
    pub(crate) fn saved(self) -> &'static str {
        match self {
            CompactVideos::Off => "off",
            CompactVideos::KeepQuality => "keep_quality",
            CompactVideos::Smaller => "smaller",
        }
    }

    /// The choice saved as `saved`, when it is one.
    pub(crate) fn of_saved(saved: &str) -> Option<CompactVideos> {
        CompactVideos::ALL
            .into_iter()
            .find(|choice| choice.saved() == saved)
    }

    /// The size a new video tile carries, `max_bytes` being what a message can hold; `None`
    /// for Off. Keep quality's is the standing one: tried only on videos large for what they
    /// show, or over `max_bytes`.
    pub(crate) fn size(self, max_bytes: u64) -> Option<SizeChoice> {
        match self {
            CompactVideos::Off => None,
            CompactVideos::KeepQuality => Some(SizeChoice::Automatic {
                only_if_large: true,
                max_bytes,
            }),
            CompactVideos::Smaller => Some(SizeChoice::Smaller { max_bytes }),
        }
    }
}

#[cfg(test)]
mod tests {
    //! The saved form round-trips; Off adds nothing.

    use super::*;

    #[test]
    fn each_choice_is_saved_and_read_back() {
        for choice in CompactVideos::ALL {
            assert_eq!(CompactVideos::of_saved(choice.saved()), Some(choice));
        }
        assert_eq!(CompactVideos::of_saved("sometimes"), None);
        assert_eq!(CompactVideos::Off.size(100), None);
    }
}
