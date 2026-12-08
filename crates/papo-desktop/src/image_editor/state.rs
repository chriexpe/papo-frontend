//! The editor's state (`docs/design.md` §14.10): what it edits, the name
//! field and Random name, Anonymize, the cropper and the gesture on its
//! stage, and what Save keeps. One state per open dialog; the shell opens
//! and closes it and carries Save out (`shell/editing.rs`).
//!
//! Pure: no SDK call, no I/O. The picture's facts arrive from the shell
//! once the SDK inspected the staged file.

use papo_sdk::{
    Anonymize, AttachmentEdit, CropRect, FrameRateChoice, SizeChoice, TrimCut, TrimGrid, TrimRange,
};
use rune::TextEdit;

use super::crop::{Corner, Crop, Rect};
use super::trim::{Trim, TrimEdit};
use super::video::VideoChoices;

/// The stage's height, in points; its width is the dialog's.
pub(crate) const STAGE_HEIGHT_PT: f32 = 320.0;
/// The dialog's width, in points.
pub(crate) const DIALOG_WIDTH_PT: f32 = 600.0;
/// Characters a file name may not hold.
const FORBIDDEN: [char; 9] = ['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

/// What the editor edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Use {
    /// A tray tile: crop shapes, name, Random name, Anonymize.
    Attachment,
    /// The profile photo: a circle, 1 : 1.
    Avatar,
    /// The profile banner: 3 : 1.
    Banner,
    /// The server's image: the rail tile's rounded square, 1 : 1.
    ServerImage,
    /// A custom emoji: a square, 1 : 1, saved at 320 × 320.
    Emoji,
    /// A webhook's image: a circle, 1 : 1, as a photo.
    WebhookImage,
}

impl Use {
    /// The fixed shape a use crops to; none for an attachment's choice.
    pub(crate) fn fixed_shape(self) -> Option<f32> {
        match self {
            Use::Attachment => None,
            Use::Avatar | Use::ServerImage | Use::Emoji | Use::WebhookImage => Some(1.0),
            Use::Banner => Some(3.0),
        }
    }
}

/// What the SDK said of the picture.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Facts {
    /// As displayed (orientation applied), in pixels.
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// "JPEG", "PNG", "GIF", "WebP".
    pub(crate) format: &'static str,
    pub(crate) size_bytes: u64,
    /// More than one frame: no stage (it can't be cropped or turned).
    pub(crate) animated: bool,
}

/// A gesture on the stage.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Gesture {
    #[default]
    Idle,
    /// The picture is dragged; the thirds show.
    Panning { last: (f32, f32) },
    /// A Free frame's corner is dragged from where it began.
    Resizing { corner: Corner, start: Rect },
}

/// What Save keeps for an attachment.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Saved {
    /// The name it is sent under, extension kept.
    pub(crate) name: String,
    pub(crate) edit: AttachmentEdit,
    /// The name it had before a random one, while Random name is on.
    pub(crate) typed: Option<String>,
    /// Sent as a spoiler.
    pub(crate) spoiler: bool,
}

/// One open editor.
pub(crate) struct Editor {
    pub(crate) use_: Use,
    /// The name without its extension (attachments).
    pub(crate) name: TextEdit,
    /// The extension, with its dot, fixed and muted (".jpg").
    pub(crate) extension: String,
    /// Random name: the field shows the random name that will be sent,
    /// and reroll draws another.
    pub(crate) random_name: bool,
    /// Spoiler: readers see the file blurred until they reveal it (attachments).
    pub(crate) spoiler: bool,
    /// The field holds a random name drawn for it (`random_attachment_name`),
    /// so the SDK keeps it. Random name on without one asks for a draw.
    drawn: bool,
    /// The name as the person had it before Random name, stem and
    /// extension: it comes back when Random name goes off.
    typed: Option<(String, String)>,
    /// The Anonymize switch, when the file is one the SDK cleans; none when
    /// it is not offered (documents, videos, HEIC).
    pub(crate) anonymize: Option<Anonymize>,
    /// The tile's own Anonymize, kept as it was where the switch is not
    /// offered (a device default on a document is the SDK's to settle).
    kept_anonymize: Anonymize,
    /// The turns and crop it was opened with: what Save keeps while the
    /// stage has no picture (not read yet, or unreadable).
    opened_cut: (u8, Option<CropRect>),
    /// The cropper, once the picture's size is known; none for a file or
    /// an animation.
    pub(crate) crop: Option<Crop>,
    pub(crate) facts: Option<Facts>,
    pub(crate) gesture: Gesture,
    /// A recording's trim, once the SDK said where it can be cut; none for
    /// any other file.
    pub(crate) trim: Option<TrimEdit>,
    /// The trim it was opened with: what Save keeps while there is no
    /// timeline.
    opened_trim: Option<TrimRange>,
    /// The video cut, size and consented resolution it was opened with,
    /// kept as they are until the video's choices are known.
    opened_export: (TrimCut, SizeChoice, Option<u32>, FrameRateChoice),
    /// A video's cut and Size, once its probe said what it is.
    pub(crate) video: Option<VideoChoices>,
}

impl Editor {
    /// An editor for an attachment named `name`, with its saved `edit`.
    /// `cleanable`: whether the SDK cleans this kind (an image or GIF).
    pub(crate) fn attachment(name: &str, edit: AttachmentEdit, cleanable: bool) -> Editor {
        let (stem, extension) = split_name(name);
        // Anonymize holds Random name on only where it cleans the file.
        let anonymized = cleanable && edit.anonymize.is_on();
        let random_name = edit.random_name || anonymized;
        Editor {
            use_: Use::Attachment,
            name: TextEdit::new(&stem),
            extension,
            random_name,
            spoiler: false,
            // A name the SDK would pick at Send (a device default, an
            // earlier draft) is drawn now instead, so it shows.
            drawn: random_name && edit.random_name_chosen,
            typed: None,
            anonymize: cleanable.then_some(edit.anonymize),
            kept_anonymize: edit.anonymize,
            opened_cut: (edit.quarter_turns, edit.crop),
            crop: None,
            facts: None,
            gesture: Gesture::Idle,
            trim: None,
            opened_trim: edit.trim,
            opened_export: (edit.cut, edit.size, edit.allow_height, edit.frame_rate),
            video: None,
        }
    }

    /// The recording can be cut on `grid`: the timeline shows, its handles
    /// where the tile's trim left them.
    pub(crate) fn set_trimming(&mut self, grid: TrimGrid) {
        self.trim = Some(TrimEdit::new(Trim::new(grid, self.opened_trim)));
    }

    /// The tile's inspection landed while the editor was open: a file the SDK cleans gets its
    /// Anonymize switch, and a recording it can cut gets its handles. Nothing the person set
    /// changes: a listening timeline keeps its playhead and play state, one with handles is
    /// left as it is.
    pub(crate) fn media_inspected(&mut self, cleanable: bool, trimming: Option<TrimGrid>) {
        if self.use_ == Use::Attachment && cleanable && self.anonymize.is_none() {
            self.anonymize = Some(self.kept_anonymize);
            if self.kept_anonymize.is_on() {
                self.random_name = true;
            }
        }
        let Some(grid) = trimming else {
            return;
        };
        match self.trim.take() {
            Some(edit) if edit.adjustable => self.trim = Some(edit),
            listening => {
                let mut edit = TrimEdit::new(Trim::new(grid, self.opened_trim));
                if let Some(listening) = listening {
                    edit.trim.seek(listening.trim.playhead_us);
                    edit.playing = listening.playing;
                }
                self.trim = Some(edit);
            }
        }
    }

    /// A recording the SDK can't cut was read, `duration_ms` long: it can be listened to.
    pub(crate) fn set_listening(&mut self, duration_ms: u64) {
        if self.trim.is_none() {
            self.trim = TrimEdit::listening(duration_ms);
        }
    }

    /// An editor for the profile photo or banner.
    pub(crate) fn profile(use_: Use) -> Editor {
        Editor {
            use_,
            name: TextEdit::new(""),
            extension: String::new(),
            random_name: false,
            spoiler: false,
            drawn: false,
            typed: None,
            anonymize: None,
            kept_anonymize: Anonymize::Off,
            opened_cut: (0, None),
            crop: None,
            facts: None,
            gesture: Gesture::Idle,
            trim: None,
            opened_trim: None,
            opened_export: (
                TrimCut::Lossless,
                SizeChoice::Original,
                None,
                FrameRateChoice::Source,
            ),
            video: None,
        }
    }

    /// The SDK inspected the picture: the stage shows (unless it is an
    /// animation), at the saved edit's turns and crop.
    pub(crate) fn inspected(&mut self, facts: Facts, edit: &AttachmentEdit) {
        // The editor's own read shows the SDK cleans this file: Anonymize is
        // offered even if the tile's inspection hadn't landed at opening.
        if self.use_ == Use::Attachment && self.anonymize.is_none() {
            self.anonymize = Some(self.kept_anonymize);
            if self.kept_anonymize.is_on() {
                self.random_name = true;
            }
        }
        if !facts.animated {
            self.crop = Some(Crop::restored(
                (facts.width, facts.height),
                (DIALOG_WIDTH_PT, STAGE_HEIGHT_PT),
                self.use_.fixed_shape(),
                edit.quarter_turns,
                edit.crop,
            ));
        }
        self.facts = Some(facts);
    }

    /// Whether Anonymize is on.
    pub(crate) fn anonymized(&self) -> bool {
        self.anonymize.is_some_and(Anonymize::is_on)
    }

    /// Spoiler flipped.
    pub(crate) fn toggle_spoiler(&mut self) {
        self.spoiler = !self.spoiler;
    }

    /// Anonymize flipped: on, it holds Random name on.
    pub(crate) fn toggle_anonymize(&mut self) {
        let Some(anonymize) = self.anonymize else {
            return;
        };
        let on = !anonymize.is_on();
        self.anonymize = Some(if on {
            Anonymize::Required
        } else {
            Anonymize::Off
        });
        if on {
            self.random_name = true;
        }
    }

    /// Random name flipped; Anonymize holds it on. Off, the name the
    /// person had comes back.
    pub(crate) fn toggle_random_name(&mut self) {
        if self.anonymized() {
            return;
        }
        self.random_name = !self.random_name;
        if !self.random_name {
            if let Some((stem, extension)) = self.typed.take() {
                self.name.replace_text(stem);
                self.extension = extension;
            }
            self.drawn = false;
        }
    }

    /// The tile's name before a random one replaced it (`typed`): Random
    /// name off brings it back.
    pub(crate) fn remember_typed(&mut self, typed: Option<&str>) {
        if let Some(typed) = typed.filter(|_| self.random_name) {
            self.typed = Some(split_name(typed));
        }
    }

    /// Whether Random name is on with no random name drawn for the field
    /// yet: the shell draws one (`drew`).
    pub(crate) fn needs_draw(&self) -> bool {
        self.random_name && !self.drawn
    }

    /// The name for reroll and Random name to draw from: the file's.
    pub(crate) fn file_name(&self) -> String {
        format!("{}{}", self.name.text, self.extension)
    }

    /// A random name was drawn (`random_attachment_name`, extension
    /// included): the field shows it, and Random name is on.
    pub(crate) fn drew(&mut self, name: &str) {
        if !self.drawn && self.typed.is_none() {
            self.typed = Some((self.name.text.clone(), self.extension.clone()));
        }
        let (stem, extension) = match name.split_once('.') {
            Some((stem, extension)) => (stem, format!(".{extension}")),
            None => (name, String::new()),
        };
        self.name.replace_text(stem);
        self.extension = extension;
        self.random_name = true;
        self.drawn = true;
    }

    /// The name field changed: the characters a file name may not hold go.
    pub(crate) fn name_edited(&mut self) {
        if self.name.text.contains(FORBIDDEN) {
            let clean: String = self
                .name
                .text
                .chars()
                .filter(|c| !FORBIDDEN.contains(c))
                .collect();
            self.name.replace_text(&clean);
        }
    }

    /// What Save keeps for an attachment: the name (stem and extension),
    /// Random name, Spoiler, Anonymize, the turns and the crop.
    pub(crate) fn saved(&self) -> Saved {
        let stem = self.name.text.trim();
        let name = format!("{stem}{}", self.extension);
        let (quarter_turns, crop) = self
            .crop
            .as_ref()
            .map_or(self.opened_cut, |crop| (crop.turns, crop.rect()));
        let typed = self
            .typed
            .as_ref()
            .filter(|_| self.random_name)
            .map(|(stem, extension)| format!("{stem}{extension}"));
        Saved {
            name,
            typed,
            spoiler: self.spoiler,
            edit: AttachmentEdit {
                anonymize: self.anonymize.unwrap_or(self.kept_anonymize),
                random_name: self.random_name,
                random_name_chosen: self.random_name && self.drawn,
                quarter_turns,
                crop,
                trim: self
                    .trim
                    .as_ref()
                    .filter(|edit| edit.adjustable)
                    .map_or(self.opened_trim, |edit| edit.trim.saved()),
                cut: self
                    .video
                    .as_ref()
                    .map_or(self.opened_export.0, |video| video.cut),
                size: self
                    .video
                    .as_ref()
                    .map_or(self.opened_export.1, VideoChoices::size_sent),
                allow_height: self
                    .video
                    .as_ref()
                    .map_or(self.opened_export.2, |video| video.allow_height),
                frame_rate: self
                    .video
                    .as_ref()
                    .map_or(self.opened_export.3, |video| video.frame_rate),
            },
        }
    }

    /// Whether Save can go: a name is left, and the stage (when there is
    /// one) has its picture's size.
    pub(crate) fn can_save(&self) -> bool {
        let named =
            self.use_ != Use::Attachment || self.random_name || !self.name.text.trim().is_empty();
        let framed = self.use_ == Use::Attachment || self.crop.is_some();
        named && framed && self.video_plannable()
    }

    /// Whether a video's choices can be sent: its plan refuses nothing (a choice that changes
    /// nothing is fine). Anything but a video always can.
    pub(crate) fn video_plannable(&self) -> bool {
        let (Some(video), Some(edit)) = (&self.video, &self.trim) else {
            return true;
        };
        let anonymize = self.anonymize.unwrap_or(self.kept_anonymize);
        match video.plan(edit.trim.saved(), anonymize) {
            // An automatic size's attempt is held to the room itself: it can start, whatever
            // the original's size; measured once it ran.
            Ok(plan) if plan.compaction.is_some() => true,
            // Expected over what the message has left: it would only fail once prepared.
            Ok(plan) => plan.expected.bytes <= video.room_bytes,
            Err(refusal) => refusal == papo_sdk::ExportRefusal::NothingToDo,
        }
    }
}

/// A file name as the field shows it: the stem, and the extension with its
/// dot (fixed and muted).
fn split_name(name: &str) -> (String, String) {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem.to_owned(), format!(".{extension}")),
        _ => (name.to_owned(), String::new()),
    }
}

mod gestures;

#[cfg(test)]
mod tests;
