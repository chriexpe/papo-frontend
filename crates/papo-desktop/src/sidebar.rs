//! The sidebar (`docs/design.md` §3, Narrow windows): the rail and the channel or Direct pane,
//! which fold together. Docked, they stand beside the conversation. Folded, the server pill
//! sits at the header's left, and pressing it opens the whole sidebar over the dimmed
//! conversation.
//!
//! Two facts decide it, and [`Sidebar::shown`] derives what shows from both:
//! - the window's width, from its last layout: under [`FOLD_BELOW_PT`] it folds, and under
//!   [`COMPACT_BELOW_PT`] the pill shows only its icon;
//! - the person's choice (Ctrl+\, ⌘\ on macOS), remembered in `layout_prefs`, which folds it on
//!   a wide window too. A narrow window never changes the choice, so it docks again once the
//!   window is wide, unless the person folded it.
//!
//! Owns these rules and whether the sidebar is open over the conversation; the views are
//! `shell::sidebar_view`'s, the shell's side `shell::sidebar`.

/// The narrowest window the sidebar docks in, in points. The design's 700 (§3) holds against
/// the real panes: docked, it leaves the conversation 406 pt (the rail 60, the pane 232 and
/// their two hairlines), room for the header's title and actions pills and the composer at
/// the largest text size and spacing.
pub(crate) const FOLD_BELOW_PT: f32 = 700.0;

/// The narrowest window whose folded pill shows the server's name beside its icon, in points
/// (§3: 520).
pub(crate) const COMPACT_BELOW_PT: f32 = 520.0;

/// How wide the window is, as the sidebar cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Width {
    /// The sidebar docks unless the person folded it.
    Wide,
    /// The sidebar folds; the pill shows the server's icon and name.
    Narrow,
    /// The sidebar folds; the pill shows only the icon.
    Compact,
}

impl Width {
    fn of(width_pt: f32) -> Width {
        if width_pt >= FOLD_BELOW_PT {
            Width::Wide
        } else if width_pt >= COMPACT_BELOW_PT {
            Width::Narrow
        } else {
            Width::Compact
        }
    }
}

/// What shows of the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shown {
    /// Beside the conversation.
    Docked,
    /// Folded into the header's pill.
    Folded,
    /// Folded, and open over the dimmed conversation.
    Open,
}

/// What Ctrl+\ does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyAction {
    /// On a wide window: the choice flips, docking or folding the sidebar.
    Choose { folded: bool },
    /// On a narrow window, where it can't dock: it opens over the conversation, or closes.
    Open(bool),
}

/// The sidebar's state for the window.
#[derive(Debug, Default)]
pub(crate) struct Sidebar {
    /// From the window's last layout; none before the first, when it counts as wide.
    width: Option<Width>,
    /// Open over the conversation. Only ever true while folded: whatever docks it clears it.
    open: bool,
    /// The keyboard is in the docked sidebar: folding it hands the keyboard to the pill.
    focus_within: bool,
}

impl Sidebar {
    /// What shows, the person having folded it by choice or not (`folded_by_choice`).
    pub(crate) fn shown(&self, folded_by_choice: bool) -> Shown {
        let wide = self.width.is_none_or(|width| width == Width::Wide);
        if wide && !folded_by_choice {
            Shown::Docked
        } else if self.open {
            Shown::Open
        } else {
            Shown::Folded
        }
    }

    /// Whether the folded pill shows only its icon.
    pub(crate) fn compact(&self) -> bool {
        self.width == Some(Width::Compact)
    }

    /// The window is `width_pt` wide. Returns whether that changed what shows.
    pub(crate) fn measured(&mut self, width_pt: f32, folded_by_choice: bool) -> bool {
        let before = (self.shown(folded_by_choice), self.compact());
        self.width = Some(Width::of(width_pt));
        self.settle(folded_by_choice);
        (self.shown(folded_by_choice), self.compact()) != before
    }

    /// What Ctrl+\ does on this window.
    pub(crate) fn key_action(&self, folded_by_choice: bool) -> KeyAction {
        match self.width {
            Some(Width::Narrow | Width::Compact) => KeyAction::Open(!self.open),
            None | Some(Width::Wide) => KeyAction::Choose {
                folded: !folded_by_choice,
            },
        }
    }

    /// The person's choice is now `folded_by_choice`: docking closes it.
    pub(crate) fn chosen(&mut self, folded_by_choice: bool) {
        self.settle(folded_by_choice);
    }

    /// Opens it over the conversation, while folded. Returns whether it opened.
    pub(crate) fn open(&mut self, folded_by_choice: bool) -> bool {
        if self.open || self.shown(folded_by_choice) == Shown::Docked {
            return false;
        }
        self.open = true;
        true
    }

    /// Closes it over the conversation. Returns whether it was open.
    pub(crate) fn close(&mut self) -> bool {
        std::mem::take(&mut self.open)
    }

    /// The keyboard came into the docked sidebar, or left it.
    pub(crate) fn focus_moved(&mut self, within: bool) {
        self.focus_within = within;
    }

    /// Whether the keyboard was in the sidebar as it folded; asked once per fold.
    pub(crate) fn take_focus_within(&mut self) -> bool {
        std::mem::take(&mut self.focus_within)
    }

    /// Docked, it is not open over anything.
    fn settle(&mut self, folded_by_choice: bool) {
        if self.shown(folded_by_choice) == Shown::Docked {
            self.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{COMPACT_BELOW_PT, FOLD_BELOW_PT, KeyAction, Shown, Sidebar};

    #[test]
    fn it_docks_until_the_window_is_narrower_than_the_threshold() {
        let mut sidebar = Sidebar::default();
        assert_eq!(sidebar.shown(false), Shown::Docked, "before any layout");
        assert!(!sidebar.measured(FOLD_BELOW_PT, false));
        assert_eq!(sidebar.shown(false), Shown::Docked);
        assert!(sidebar.measured(FOLD_BELOW_PT - 1.0, false));
        assert_eq!(sidebar.shown(false), Shown::Folded);
        assert!(!sidebar.compact());
        assert!(!sidebar.measured(COMPACT_BELOW_PT, false), "same class");
        assert!(sidebar.measured(COMPACT_BELOW_PT - 1.0, false));
        assert!(sidebar.compact());
        assert!(sidebar.measured(1200.0, false));
        assert_eq!(sidebar.shown(false), Shown::Docked, "docks again");
    }

    #[test]
    fn docking_by_width_closes_it_and_a_choice_survives_resizing() {
        let mut sidebar = Sidebar::default();
        sidebar.measured(600.0, false);
        assert!(sidebar.open(false));
        assert_eq!(sidebar.shown(false), Shown::Open);
        sidebar.measured(900.0, false);
        assert_eq!(sidebar.shown(false), Shown::Docked);
        sidebar.measured(600.0, false);
        assert_eq!(sidebar.shown(false), Shown::Folded, "docking closed it");
        // Folded by choice: wide again, it stays folded and open.
        assert!(sidebar.open(true));
        sidebar.measured(900.0, true);
        assert_eq!(sidebar.shown(true), Shown::Open);
    }

    #[test]
    fn the_key_chooses_on_a_wide_window_and_opens_on_a_narrow_one() {
        let mut sidebar = Sidebar::default();
        sidebar.measured(900.0, false);
        assert_eq!(
            sidebar.key_action(false),
            KeyAction::Choose { folded: true }
        );
        assert_eq!(
            sidebar.key_action(true),
            KeyAction::Choose { folded: false }
        );
        sidebar.measured(500.0, false);
        assert_eq!(sidebar.key_action(false), KeyAction::Open(true));
        sidebar.open(false);
        assert_eq!(sidebar.key_action(false), KeyAction::Open(false));
    }

    #[test]
    fn docking_by_choice_closes_it_and_a_docked_sidebar_never_opens() {
        let mut sidebar = Sidebar::default();
        sidebar.measured(900.0, true);
        assert!(!sidebar.open(false), "docked");
        assert!(sidebar.open(true));
        sidebar.chosen(false);
        assert_eq!(sidebar.shown(false), Shown::Docked);
        assert!(!sidebar.close(), "already closed");
    }
}
