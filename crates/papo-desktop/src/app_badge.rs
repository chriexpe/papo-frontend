//! The APP badge (`docs/design.md` §10, Members pane): after the name of an author who is an
//! app (a webhook) or bridged from elsewhere (an external author, a wormhole's), so they are not
//! taken for a person of this server. Who is one is the SDK's (`AuthorIdentity`).
//!
//! Owns the badge's look; where it goes is the name's owner's.

use rune::{El, el, text};

use crate::design::{CHIP_RADIUS, Look, SPACE_SM, TYPE_CAPTION_STRONG};
use crate::strings;

/// The badge: caption at 600 on `surface.code`, a chip's corners.
pub(crate) fn app_badge(look: &Look) -> El {
    el().key("app-badge")
        .px(look.space(SPACE_SM))
        .radius(look.radius(CHIP_RADIUS))
        .fill(look.palette.surface_code)
        .child(
            text(strings::app_badge())
                .font(look.font(TYPE_CAPTION_STRONG))
                .color(look.palette.text_secondary),
        )
}
