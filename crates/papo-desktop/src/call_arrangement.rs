//! The layouts a call's tiles can take (`docs/design.md` §17.2, §17.4, §17.7; Christian,
//! 2026-12-01: every surface offers every layout, and Automatic makes each one work at what it
//! can best offer).
//!
//! - Grid: everyone in rows; a tile spotlit by hand still takes the stage, arranged as
//!   Automatic.
//! - Spotlight, people beside: the spotlit picture, the others in a column at its right.
//! - Spotlight, people below: the spotlit picture, the others in a row under it.
//! - Picture alone (the call viewer's): the picture, the person talking in its corner.
//! - Automatic: what the room reads as (§17.12).
//!
//! Owns the choice and the arrangement it comes to; the rule that reads a room is
//! `call_scene`'s, the tiles `call_stage`'s, the choice's storage `call_layouts`'.

/// The layout a person chose for a surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CallLayout {
    /// Beside or below, whichever suits the room.
    #[default]
    Automatic,
    Grid,
    Beside,
    Below,
    /// The call viewer's picture alone, the talker in its corner.
    Alone,
}

impl CallLayout {
    /// How it is saved.
    pub(crate) fn name(self) -> &'static str {
        match self {
            CallLayout::Automatic => "automatic",
            CallLayout::Grid => "grid",
            CallLayout::Beside => "beside",
            CallLayout::Below => "below",
            CallLayout::Alone => "alone",
        }
    }

    /// The layout saved as `name`; anything else is Automatic.
    pub(crate) fn named(name: &str) -> CallLayout {
        match name {
            "grid" => CallLayout::Grid,
            "beside" => CallLayout::Beside,
            "below" => CallLayout::Below,
            "alone" => CallLayout::Alone,
            _ => CallLayout::Automatic,
        }
    }
}

/// How the tiles go, once the choice met the room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arrangement {
    Grid,
    Beside,
    Below,
    Alone,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_layout_s_name_reads_back() {
        for layout in [
            CallLayout::Automatic,
            CallLayout::Grid,
            CallLayout::Beside,
            CallLayout::Below,
            CallLayout::Alone,
        ] {
            assert_eq!(CallLayout::named(layout.name()), layout);
        }
        assert_eq!(CallLayout::named("sideways"), CallLayout::Automatic);
    }
}
