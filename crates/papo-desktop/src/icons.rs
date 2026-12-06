//! The app's icons (`docs/design.md` §13): Papo's line icons on a 24-unit
//! grid and its presence marks on a 10-unit grid, each SVG file in
//! `assets/icons/` embedded whole. Rune reads the root `<svg>` as a group
//! and passes its paint attributes down, and a body that names no colour of
//! its own draws in the colour of the element that shows it, so the icons
//! stay neutral (§1).
//!
//! Owns only the shapes and the check that every committed file is one
//! Rune draws that way; sizes and colours come from `design` through the
//! views that use them. `assets/icons/` mirrors the whole design handoff
//! (`docs/papo-icons/`); a file is declared here by the slice that first
//! draws it.

use rune::Icon;

/// The line icons' grid, in SVG units square.
const LINE_VIEW: f32 = 24.0;
/// The presence marks' grid, in SVG units square.
const PRESENCE_VIEW: f32 = 10.0;

/// A line icon from `assets/icons/Icons/{file}.svg`.
macro_rules! line_icon {
    ($(#[$doc:meta])* $name:ident, $file:literal) => {
        $(#[$doc])*
        pub(crate) static $name: Icon = Icon {
            name: concat!("papo-", $file),
            view: LINE_VIEW,
            // From the crate's root, so the macro reads the same file from any module.
            body: include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/icons/Icons/",
                $file,
                ".svg"
            )),
        };
    };
}

/// A presence mark from `assets/icons/Presence/{file}.svg`.
macro_rules! presence_mark {
    ($(#[$doc:meta])* $name:ident, $file:literal) => {
        $(#[$doc])*
        pub(crate) static $name: Icon = Icon {
            name: concat!("papo-presence-", $file),
            view: PRESENCE_VIEW,
            body: include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/icons/Presence/",
                $file,
                ".svg"
            )),
        };
    };
}

line_icon!(
    /// The Appearance page in the settings nav.
    PALETTE,
    "palette"
);
line_icon!(
    /// The Notifications page in the settings nav.
    BELL,
    "bell"
);
line_icon!(
    /// The Privacy and security page in the settings nav.
    SHIELD,
    "shield"
);
line_icon!(
    /// The Diagnostics page in the settings nav.
    PULSE,
    "pulse"
);
line_icon!(
    /// The General page in the settings nav.
    GLOBE,
    "globe"
);
line_icon!(
    /// The Conversations page in the settings nav: square, so it never
    /// reads as Direct messages.
    CHAT,
    "chat"
);
line_icon!(
    /// Remove the selected background colour.
    MINUS,
    "minus"
);
line_icon!(
    /// Arrange the background colours in harmony.
    SHUFFLE,
    "shuffle"
);
line_icon!(
    /// Members (the actions pill).
    MEMBERS,
    "members"
);
line_icon!(
    /// A sub-page row's end; the next presets.
    CHEVRON_RIGHT,
    "chevron-right"
);
line_icon!(
    /// The previous presets.
    CHEVRON_LEFT,
    "chevron-left"
);
line_icon!(
    /// Add reaction, the add chip.
    SMILE_PLUS,
    "smile-plus"
);
line_icon!(
    /// View reactions.
    SMILE,
    "smile"
);
line_icon!(
    /// More: the message menu.
    MORE,
    "more"
);
line_icon!(
    /// Pin message, pins.
    PIN,
    "pin"
);
line_icon!(
    /// Unpin message.
    PIN_OFF,
    "pin-off"
);
line_icon!(
    /// Copy text, Copy link.
    COPY,
    "copy"
);
line_icon!(
    /// The provider viewer's Copy link (`docs/design.md` §15.5).
    LINK,
    "link"
);
line_icon!(
    /// Copy as Markdown.
    MARKDOWN,
    "markdown"
);
line_icon!(
    /// Copy ID.
    ID,
    "id"
);
line_icon!(
    /// Delete message.
    TRASH,
    "trash"
);
line_icon!(
    /// Open link.
    EXTERNAL,
    "external"
);
line_icon!(
    /// Back: the reactions list to its menu.
    ARROW_LEFT,
    "arrow-left"
);
line_icon!(
    /// Close, cancel, clear.
    X,
    "x"
);
line_icon!(
    /// Add server (rail), Add account.
    PLUS,
    "plus"
);
line_icon!(
    /// Server settings (the server card's ⚙).
    GEAR,
    "gear"
);
line_icon!(
    /// Accounts on this server (the server pill's ⇄).
    SWITCH,
    "switch"
);
line_icon!(
    /// The current choice, a done task, Save edit.
    CHECK,
    "check"
);
line_icon!(
    /// A text channel.
    HASH,
    "hash"
);
line_icon!(
    /// A voice channel.
    SPEAKER,
    "speaker"
);
line_icon!(
    /// The microphone on (§17): the call's Microphone control.
    MIC,
    "mic"
);
line_icon!(
    /// The microphone off (§17): the call's control, a person's mark.
    MIC_OFF,
    "mic-off"
);
line_icon!(
    /// The call's sound on: its Sound control (§17.2).
    HEADPHONES,
    "headphones"
);
line_icon!(
    /// The call's sound off: its Sound control, a person's mark (§17.2).
    HEADPHONES_OFF,
    "headphones-off"
);
line_icon!(
    /// The camera on (§17.2): the call's Camera control while it is on, Join with it.
    CAMERA,
    "camera"
);
line_icon!(
    /// The camera off (§17.2): the call's Camera control while it is off.
    CAMERA_OFF,
    "camera-off"
);
line_icon!(
    /// Spotlight a tile (§17.2): the picture large, everyone else in a column beside it.
    SPOTLIGHT,
    "spotlight"
);
line_icon!(
    /// The call's layout: Automatic (beside or below, as the room suits).
    LAYOUT_AUTO,
    "layout-auto"
);
line_icon!(
    /// The call's layout: the spotlit picture, everyone else beside it.
    LAYOUT_BESIDE,
    "layout-beside"
);
line_icon!(
    /// The call's layout: the spotlit picture, everyone else below it.
    LAYOUT_BELOW,
    "layout-below"
);
line_icon!(
    /// The call viewer's layout: the picture alone, the talker in its corner.
    LAYOUT_ALONE,
    "layout-alone"
);
line_icon!(
    /// Shrink the call's video stage to its strip (§17.2).
    CHEVRON_UP,
    "chevron-up"
);
line_icon!(
    /// Hide chat (§17.2): the video stage takes the conversation.
    CHAT_OFF,
    "chat-off"
);
line_icon!(
    /// The call's video elsewhere (§17.4): the pill's Video, the floating picture.
    PIP,
    "pip"
);
line_icon!(
    /// Show everyone (§17.2): the grid back, from the spotlit tile; the pill's Show the call
    /// here (§17.4).
    GRID,
    "grid"
);
line_icon!(
    /// A screen share: a tile's chip on someone's screen (§17.2).
    SCREEN_SHARE,
    "screen-share"
);
line_icon!(
    /// Leave the call: a handset put down (§17.2).
    LEAVE_CALL,
    "leave-call"
);
line_icon!(
    /// Open the unread catch-up block (⌛).
    HOURGLASS,
    "hourglass"
);
line_icon!(
    /// Jump to the newest message (↓).
    ARROW_DOWN,
    "arrow-down"
);
line_icon!(
    /// The "Unread" chip that ends a skipped block.
    ARROW_UP,
    "arrow-up"
);
line_icon!(
    /// The reply bar's mention switch.
    AT,
    "at"
);
line_icon!(
    /// Waiting: an arc, turned while it shows.
    SPINNER,
    "spinner"
);
line_icon!(
    /// Send, on the accent.
    SEND,
    "send"
);
line_icon!(
    /// Queued or sending: the time slot of an unsent message or change.
    CLOCK,
    "clock"
);
line_icon!(
    /// A failed or unknown send, in the danger colour.
    WARNING,
    "warning"
);
line_icon!(
    /// Reply (the reply bar).
    REPLY,
    "reply"
);
line_icon!(
    /// Edit message (the edit bar).
    EDIT,
    "edit"
);
line_icon!(
    /// Ban, on a profile card.
    BAN,
    "ban"
);
line_icon!(
    /// Block and Unblock, on a profile card.
    BLOCK,
    "block"
);
line_icon!(
    /// A DM's profile pane.
    USER,
    "user"
);
line_icon!(
    /// Direct messages: the rail's Direct.
    DIRECT,
    "direct"
);
line_icon!(
    /// A reply line in Extra compact, where no elbow fits.
    REPLY_LINE,
    "reply-line"
);
line_icon!(
    /// New message, in Direct's pill.
    NEW_MESSAGE,
    "new-message"
);
line_icon!(
    /// Search: the actions pill's 🔍.
    SEARCH,
    "search"
);
line_icon!(
    /// The `has:` filter in the search field's list.
    PAPERCLIP,
    "paperclip"
);
line_icon!(
    /// The date filters in the search field's list.
    CALENDAR,
    "calendar"
);
line_icon!(
    /// A choice that opens a menu: the search scope.
    CHEVRON_DOWN,
    "chevron-down"
);

presence_mark!(
    /// Available: a filled disc.
    PRESENCE_ONLINE,
    "online"
);
presence_mark!(
    /// Away: a crescent.
    PRESENCE_AWAY,
    "away"
);
presence_mark!(
    /// Busy: a disc with a bar cut out.
    PRESENCE_BUSY,
    "busy"
);
presence_mark!(
    /// Offline: a ring.
    PRESENCE_OFFLINE,
    "offline"
);

line_icon!(
    /// A picture that could not load (§14.4).
    IMAGE_OFF,
    "image-off"
);
line_icon!(
    /// A hidden spoiler's mark: sensitive media until revealed (§14.10's spoiler tile).
    EYE_OFF,
    "eye-off"
);
line_icon!(
    /// Save: a file card's button, the media menu's Save, the viewer's Save (§14.6–§14.8).
    DOWNLOAD,
    "download"
);
line_icon!(
    /// Show in folder and Save as… (§14.6, §14.7).
    FOLDER,
    "folder"
);
line_icon!(
    /// The viewer's Zoom in (§14.8).
    ZOOM_IN,
    "zoom-in"
);
line_icon!(
    /// The viewer's Zoom out (§14.8).
    ZOOM_OUT,
    "zoom-out"
);
line_icon!(
    /// The viewer's Jump to message (§14.8).
    JUMP,
    "jump"
);

line_icon!(
    /// A tray tile whose picture goes anonymized, and the editor's
    /// Anonymize row.
    ANONYMOUS,
    "anonymous"
);
line_icon!(
    /// A tray tile whose name goes random.
    RENAMED,
    "renamed"
);
line_icon!(
    /// A tray tile whose recording or video goes trimmed.
    CUT,
    "cut"
);
line_icon!(
    /// A tray tile whose video goes made smaller (a size other than its own).
    COMPRESS,
    "compress"
);
line_icon!(
    /// The image editor's Rotate.
    ROTATE,
    "rotate"
);
line_icon!(
    /// Either end of the image editor's zoom slider.
    IMAGE,
    "image"
);
line_icon!(
    /// A tray tile's Edit.
    CROP,
    "crop"
);
line_icon!(
    /// A video's play: the control bar, a waiting video's play button, an album cell's mark
    /// (§14.5).
    PLAY,
    "play"
);
line_icon!(
    /// A playing video's pause (§14.5).
    PAUSE,
    "pause"
);
line_icon!(
    /// A video's sound is off: the button at rest and the control bar's volume (§14.5).
    VOLUME_OFF,
    "volume-off"
);
line_icon!(
    /// The control bar's full screen: it opens the viewer (§14.5).
    FULLSCREEN,
    "fullscreen"
);
line_icon!(
    /// A video that can't play (§14.5).
    VIDEO,
    "video"
);

mod picker;
pub(crate) use picker::*;

#[cfg(test)]
mod tests;
