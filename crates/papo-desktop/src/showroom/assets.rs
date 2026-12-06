//! The showroom's media: real artifacts of Papo's own development, bundled into the binary
//! (`assets/showroom/`, provenance in its `SOURCES.md`), so a sample message's pictures, clip and
//! sound draw offline, before any account exists, through the same media store and decoders as a
//! server's. Each has a fixed sample identity: the store asks for bytes by it, and only this
//! module answers.
//!
//! Owns the bytes and what an attachment says of them (name, type, size); which message carries
//! which is the channels'.

use papo_sdk::Uuid;

use super::cast::id;

/// One bundled piece of media, as an attachment describes it.
pub(crate) struct Asset {
    pub(crate) id: Uuid,
    /// The file name a card or the viewer shows.
    pub(crate) name: &'static str,
    pub(crate) mime: &'static str,
    /// Width and height in pixels, for the box reserved before it decodes; none for a file
    /// that is not a picture or a video.
    pub(crate) size_px: Option<(u32, u32)>,
    /// The file's bytes; empty for a file card, which only names a file and is never fetched.
    pub(crate) bytes: &'static [u8],
    /// The size a card shows.
    pub(crate) size_bytes: u64,
}

/// Declares one bundled asset from its file in `assets/showroom/`.
macro_rules! bundled {
    ($name:ident, $n:literal, $file:literal, $mime:literal, $w:literal x $h:literal) => {
        pub(super) const $name: Asset = Asset {
            id: id($n),
            name: $file,
            mime: $mime,
            size_px: Some(($w, $h)),
            bytes: include_bytes!(concat!("../../assets/showroom/", $file)),
            size_bytes: include_bytes!(concat!("../../assets/showroom/", $file)).len() as u64,
        };
    };
    ($name:ident, $n:literal, $file:literal, $mime:literal) => {
        pub(super) const $name: Asset = Asset {
            id: id($n),
            name: $file,
            mime: $mime,
            size_px: None,
            bytes: include_bytes!(concat!("../../assets/showroom/", $file)),
            size_bytes: include_bytes!(concat!("../../assets/showroom/", $file)).len() as u64,
        };
    };
}

bundled!(ANDROID_PLUGIN_INLINE, 0x401, "egui-android-plugin-inline.jpg", "image/jpeg", 554 x 1200);
bundled!(ANDROID_PLUGIN_OVERLAY, 0x402, "egui-android-plugin-overlay.jpg", "image/jpeg", 554 x 1200);
bundled!(WINDOWS_OPENGL_ERROR, 0x403, "windows-opengl-error.jpg", "image/jpeg", 1120 x 150);
bundled!(EGUI_WINDOWS, 0x404, "egui-windows.jpg", "image/jpeg", 1275 x 790);
bundled!(EGUI_CALL_WINDOW, 0x405, "egui-call-window.jpg", "image/jpeg", 488 x 233);
bundled!(PLUGIN_TINYGO, 0x407, "plugin-tinygo.jpg", "image/jpeg", 658 x 549);
bundled!(PLUGIN_SMOKE, 0x408, "plugin-smoke.webm", "video/webm", 720 x 500);
bundled!(MEMORY, 0x409, "memory-1-4-gib.jpg", "image/jpeg", 460 x 175);
bundled!(EGUI_SERVER_CARD, 0x40a, "egui-server-card.jpg", "image/jpeg", 974 x 472);
bundled!(EGUI_APPEARANCE, 0x40b, "egui-appearance.jpg", "image/jpeg", 1033 x 739);
bundled!(EGUI_DEMO_MODE, 0x40c, "egui-demo-mode.jpg", "image/jpeg", 1168 x 780);
bundled!(RUNE_SPIKE, 0x40d, "rune-spike.jpg", "image/jpeg", 1280 x 800);
bundled!(RUNE_DELETE_CONFIRM, 0x40e, "rune-delete-confirm.jpg", "image/jpeg", 410 x 249);
bundled!(COMPOSE_SPACING, 0x40f, "compose-spacing.jpg", "image/jpeg", 393 x 587);
bundled!(DEMO_ANIMATION, 0x410, "demo-animation.gif", "image/gif", 480 x 320);
bundled!(RUNE_RECORDING, 0x411, "rune-recording.jpg", "image/jpeg", 675 x 492);
bundled!(COMPOSE_CALL_BAR, 0x412, "compose-call-bar.jpg", "image/jpeg", 811 x 470);
bundled!(SOUND_CHECK, 0x413, "sound-check.ogg", "audio/ogg");
bundled!(RUNE_CURRENT, 0x414, "rune-current.jpg", "image/jpeg", 1280 x 900);
bundled!(RUNE_APPEARANCE_STEP, 0x415, "rune-appearance-step.jpg", "image/jpeg", 1200 x 771);
bundled!(DESKTOP_IN_MOTION, 0x416, "desktop-in-motion.webm", "video/webm", 960 x 676);
// Composites made from the screenshots above, where no capture of the moment was kept
// (`SOURCES.md`).
bundled!(ANDROID_KEYBOARD, 0x417, "egui-android-keyboard.jpg", "image/jpeg", 554 x 1200);
bundled!(PIP_FIXED, 0x418, "pip-fixed.jpg", "image/jpeg", 393 x 587);
bundled!(PLATFORM_LINUX, 0x419, "platform-linux.jpg", "image/jpeg", 961 x 732);
bundled!(PLATFORM_WINDOWS, 0x41a, "platform-windows.jpg", "image/jpeg", 961 x 732);
bundled!(PLATFORM_MACOS, 0x41b, "platform-macos.jpg", "image/jpeg", 961 x 732);

/// The SVG icon set, as a file card: 104 icons zipped (`docs/papo-icons/`).
pub(super) const ICONS_ARCHIVE: Asset = Asset {
    id: id(0x480),
    name: "papo-icons.zip",
    mime: "application/zip",
    size_px: None,
    bytes: &[],
    size_bytes: 32_558,
};

/// The design notes, as a file card (`docs/design.md` as of December 2026).
pub(super) const DESIGN_NOTES: Asset = Asset {
    id: id(0x481),
    name: "design.md",
    mime: "text/markdown",
    size_px: None,
    bytes: &[],
    size_bytes: 196_137,
};

/// Every asset a sample message can name.
const ALL: [&Asset; 28] = [
    &ANDROID_PLUGIN_INLINE,
    &ANDROID_PLUGIN_OVERLAY,
    &WINDOWS_OPENGL_ERROR,
    &EGUI_WINDOWS,
    &EGUI_CALL_WINDOW,
    &PLUGIN_TINYGO,
    &PLUGIN_SMOKE,
    &MEMORY,
    &EGUI_SERVER_CARD,
    &EGUI_APPEARANCE,
    &EGUI_DEMO_MODE,
    &RUNE_SPIKE,
    &RUNE_DELETE_CONFIRM,
    &COMPOSE_SPACING,
    &DEMO_ANIMATION,
    &RUNE_RECORDING,
    &COMPOSE_CALL_BAR,
    &SOUND_CHECK,
    &RUNE_CURRENT,
    &RUNE_APPEARANCE_STEP,
    &DESKTOP_IN_MOTION,
    &ANDROID_KEYBOARD,
    &PIP_FIXED,
    &PLATFORM_LINUX,
    &PLATFORM_WINDOWS,
    &PLATFORM_MACOS,
    &ICONS_ARCHIVE,
    &DESIGN_NOTES,
];

/// The bytes of sample media `id` (an attachment's, or a card's picture); none for an identity
/// that names no bundled bytes.
pub(crate) fn bytes_of(id: Uuid) -> Option<&'static [u8]> {
    ALL.iter()
        .find(|asset| asset.id == id)
        .map(|asset| asset.bytes)
        .filter(|bytes| !bytes.is_empty())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_asset_has_its_own_identity_and_every_fetched_one_has_bytes() {
        let ids: HashSet<Uuid> = ALL.iter().map(|asset| asset.id).collect();
        assert_eq!(ids.len(), ALL.len());
        for asset in ALL {
            let card = asset.bytes.is_empty();
            assert_eq!(
                card,
                asset.size_px.is_none() && asset.mime != "audio/ogg",
                "{}",
                asset.name
            );
            assert!(asset.size_bytes > 0, "{}", asset.name);
        }
    }

    #[test]
    fn pictures_decode_at_the_size_their_attachment_claims() {
        for asset in ALL {
            let Some((width, height)) = asset.size_px else {
                continue;
            };
            if asset.mime.starts_with("video/") {
                continue;
            }
            let picture = image::load_from_memory(asset.bytes)
                .unwrap_or_else(|error| panic!("{} does not decode: {error}", asset.name));
            assert_eq!(
                (picture.width(), picture.height()),
                (width, height),
                "{}",
                asset.name
            );
        }
    }
}
