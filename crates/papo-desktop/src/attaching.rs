//! Adding files to the tray (`docs/design.md` §14.1): which of the files
//! offered (by the chooser, a paste or a drop) are taken, which are refused
//! and why, what kind of tile each makes, and the name a pasted picture gets.
//!
//! Pure rules over what the shell read from the files: the limits are the
//! SDK's public ones (`MAX_ATTACHMENTS_PER_MESSAGE`, `MAX_ATTACHMENT_BYTES`,
//! `MAX_MESSAGE_ATTACHMENT_BYTES`), and the SDK enforces them again when it
//! stages and sends. Reading the files and staging them is the shell's
//! (`shell/attaching.rs`); the refusal's words are `notice`'s.

use papo_sdk::{
    MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS_PER_MESSAGE, MAX_EDITABLE_VIDEO_BYTES,
    MAX_MESSAGE_ATTACHMENT_BYTES,
};

use papo_sdk_ui::AttachmentKind;

use crate::composer::tray::TileKind;

/// The most bytes a picture may have for its tile to be decoded; a larger
/// one is drawn as a file tile, so a tile never holds a huge decode. The
/// SDK's limit, so the sent message draws it as the same kind.
pub(crate) const THUMBNAIL_SOURCE_MAX_BYTES: u64 = papo_sdk_ui::MAX_PICTURE_BYTES;

/// What the shell found about one file offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Offered {
    /// A file of `size_bytes`; `editable_video` when its first bytes say MP4, MOV or
    /// Matroska video, which may be over the limit to be trimmed or fitted before Send.
    File {
        name: String,
        size_bytes: u64,
        editable_video: bool,
    },
    /// A folder: never attached.
    Folder,
    /// A file that could not be opened or measured.
    Unreadable { name: String },
}

/// Why files were not added. One notice says the first of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// The tray was full: some files were left out.
    TooMany,
    /// One file over the per-file limit.
    TooLarge { name: String },
    /// Several files over the per-file limit.
    ManyTooLarge { count: usize },
    /// A video over even the limit of a video kept to be trimmed or fitted.
    TooLargeToEdit { name: String },
    /// The files together would pass the per-message limit.
    TooMuchTogether,
    /// A folder was offered.
    Folder,
    /// The outgoing storage allowance cannot admit another copy.
    StorageBudget,
    /// A file could not be read.
    Unreadable { name: String },
    /// An image the SDK cannot clean (HEIC, TIFF, RAW) while Anonymize is
    /// on: never sent as it is.
    CannotAnonymize { name: String },
}

/// What one offer comes to: the indices (into the offer) of the files
/// taken, in order, and the first refusal, if any.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Plan {
    pub(crate) taken: Vec<usize>,
    pub(crate) refused: Option<Refused>,
}

/// Which of `offered` a tray holding `held` files of `held_bytes` takes.
/// Files that pass are taken even when others are refused (§14.1).
pub(crate) fn plan(offered: &[Offered], held: usize, held_bytes: u64) -> Plan {
    let mut taken = Vec::new();
    let mut count = held;
    let mut bytes = held_bytes;
    let mut too_large: Vec<&str> = Vec::new();
    let mut too_many = false;
    let mut together = false;
    let mut folder = false;
    let mut unreadable: Option<&str> = None;
    let mut too_large_to_edit: Option<&str> = None;
    for (index, offer) in offered.iter().enumerate() {
        match offer {
            Offered::Folder => folder = true,
            Offered::Unreadable { name } => {
                unreadable.get_or_insert(name);
            }
            Offered::File {
                name,
                size_bytes,
                editable_video,
            } => {
                let oversized = *size_bytes > MAX_ATTACHMENT_BYTES;
                if oversized && *editable_video && *size_bytes > MAX_EDITABLE_VIDEO_BYTES {
                    too_large_to_edit.get_or_insert(name);
                } else if oversized && !*editable_video {
                    too_large.push(name);
                } else if count >= MAX_ATTACHMENTS_PER_MESSAGE {
                    too_many = true;
                } else if oversized {
                    // Sent only once trimmed or fitted: what it takes of the message is the
                    // result's, counted then.
                    taken.push(index);
                    count += 1;
                } else if bytes.saturating_add(*size_bytes) > MAX_MESSAGE_ATTACHMENT_BYTES {
                    together = true;
                } else {
                    taken.push(index);
                    count += 1;
                    bytes += size_bytes;
                }
            }
        }
    }
    let refused = if too_many {
        Some(Refused::TooMany)
    } else if let [name] = too_large.as_slice() {
        Some(Refused::TooLarge {
            name: (*name).to_owned(),
        })
    } else if !too_large.is_empty() {
        Some(Refused::ManyTooLarge {
            count: too_large.len(),
        })
    } else if let Some(name) = too_large_to_edit {
        Some(Refused::TooLargeToEdit {
            name: name.to_owned(),
        })
    } else if together {
        Some(Refused::TooMuchTogether)
    } else if folder {
        Some(Refused::Folder)
    } else {
        unreadable.map(|name| Refused::Unreadable {
            name: name.to_owned(),
        })
    };
    Plan { taken, refused }
}

/// Leading bytes needed by the shared local attachment preview rule.
pub(crate) const HEAD_BYTES: usize = papo_sdk_ui::ATTACHMENT_PREVIEW_HEAD_BYTES;

/// The native tile for the SDK's preview classification; media inspection remains in core.
pub(crate) fn kind_of(head: &[u8], size_bytes: u64, name: &str) -> TileKind {
    match papo_sdk_ui::classify_attachment_preview(head, size_bytes, name) {
        AttachmentKind::Image => TileKind::Image,
        AttachmentKind::Gif => TileKind::Gif,
        AttachmentKind::Video => TileKind::Video,
        AttachmentKind::Audio => TileKind::Audio,
        _ => TileKind::File,
    }
}

/// Whether a file starting with `head`, of tile kind `kind`, is a video the SDK can trim or fit
/// (an ISO media or Matroska file): such a video may be over the per-file limit. The SDK
/// checks again as it stages.
pub(crate) fn editable_video(head: &[u8], kind: &TileKind) -> bool {
    *kind == TileKind::Video
        && (head.get(4..8) == Some(b"ftyp") || head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]))
}

/// The name for a pasted picture: `base` ("image.png") for the first,
/// "image (2).png" and on for the next ones in the same message, skipping
/// names `taken` already uses.
pub(crate) fn pasted_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_owned();
    }
    let (stem, extension) = base.rsplit_once('.').unwrap_or((base, ""));
    // A tray holds at most ten files, so one of the first eleven numbers
    // is always free.
    let last = u32::try_from(MAX_ATTACHMENTS_PER_MESSAGE + 1).unwrap_or(u32::MAX);
    (2_u32..=last)
        .map(|n| {
            if extension.is_empty() {
                format!("{stem} ({n})")
            } else {
                format!("{stem} ({n}).{extension}")
            }
        })
        .find(|name| !taken(name))
        .unwrap_or_else(|| base.to_owned())
}

/// The extension a file tile shows in its block: up to four characters,
/// upper case ("PDF", "TAR"); empty when the name has none.
pub(crate) fn extension_label(name: &str) -> String {
    name.rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .map(|(_, extension)| extension.chars().take(4).collect::<String>().to_uppercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
