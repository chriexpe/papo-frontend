//! What names a settings row ([`RowId`]) and what a row asks for ([`Change`]).
//!
//! Owns these shapes; what each row shows is `rows`', what a change does the shell's.

use papo_sdk::Uuid;

use super::Presence;
use super::colour_field;
use super::sizes::SizeSetting;
use crate::appearance::ShapeValue;
use crate::appearance::presets::Direction;
use crate::design::{Accent, Density, Theme};
use crate::general_settings::Language;

/// One row, by what it sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum RowId {
    /// Server settings › Overview's rows.
    ServerName,
    ServerImage,
    ServerAccess,
    ServerPassword,
    /// Going public, which signs everyone out: it asks first.
    ServerMakePublic,
    /// Channels' rows.
    CreateChannel,
    CreateCategory,
    /// A channel or category in the list, by id.
    ServerChannel(Uuid),
    NewChannelName,
    NewChannelType,
    NewChannelCategory,
    NewChannelCreate,
    ChannelName(Uuid),
    ChannelTopic(Uuid),
    ChannelType(Uuid),
    ChannelCategory(Uuid),
    /// "Everyone can read, write and join" on an open channel.
    ChannelOpen(Uuid),
    /// Limit to roles…, or Add a role…: the roles not listed yet.
    ChannelAddRole(Uuid),
    /// A listed role's switch on a channel.
    ChannelAccess(Uuid, Uuid, super::scope::AccessBit),
    /// A listed role taken off a channel.
    ChannelRemoveRole(Uuid, Uuid),
    DeleteChannel(Uuid),
    /// Roles' rows: Create role's field, then each role in the list.
    CreateRole,
    ServerRoleItem(Uuid),
    RoleName(Uuid),
    /// The colour's swatches, and on the custom colour's page its field.
    RoleColour(Uuid),
    RoleColourDisc(Uuid),
    RoleColourHex(Uuid),
    RolePermission(Uuid, super::scope::RolePerm),
    RolePeople(Uuid),
    DeleteRole(Uuid),
    /// Someone the search found, given the role; someone who has it, losing it.
    RoleAdd(Uuid, Uuid),
    RoleRemove(Uuid, Uuid),
    /// The people search, and the lines a list of people ends with.
    ListSearch,
    PeopleNone(super::scope::PeopleList),
    PeopleMore(super::scope::PeopleList),
    /// A person with no button here: the owner, or the account itself.
    Person(Uuid),
    /// A role whose permissions the backend's record leaves incomplete: it can't be changed.
    RoleLocked(Uuid),
    /// A member who can be banned; a banned person who can be let back.
    Ban(Uuid),
    Unban(Uuid),
    /// Emoji's rows: Add emoji's name field, then each emoji with Delete.
    CreateEmoji,
    /// The grid of the server's emoji.
    EmojiGrid,
    /// Audit log: the chips row, one chip, an entry, the line instead of entries, Load more.
    AuditChips,
    AuditChip(super::audit_filter::AuditChip),
    AuditEntry(Uuid),
    AuditState,
    AuditMore,
    ServerEmojiItem(Uuid),
    /// The lines the emoji list ends with: none match, or how many more.
    EmojiNone,
    EmojiMore,
    /// Webhooks' rows: Create webhook, each webhook, and the list's state when not shown.
    CreateWebhook,
    ServerWebhookItem(Uuid),
    WebhooksState,
    NewWebhookName,
    NewWebhookChannel,
    NewWebhookCreate,
    WebhookDisplayName(Uuid),
    WebhookName(Uuid),
    WebhookChannel(Uuid),
    /// The open webhook's image.
    WebhookImage,
    /// Right after it is made: where to post, and its token, each with Copy.
    WebhookUrl(Uuid),
    WebhookToken(Uuid),
    RevokeWebhook(Uuid),
    /// The profile photo.
    Photo,
    /// The profile banner.
    Banner,
    /// "Anonymize new attachments".
    AnonymizeNew,
    Nickname,
    Status,
    About,
    Presence,
    TypingPhrase,
    Blocked,
    /// A blocked person, by their user id.
    BlockedPerson(Uuid),
    Password,
    /// Change password's form.
    PasswordForm,
    SignOut,
    Theme,
    Background,
    Accent,
    Density,
    Grouped,
    Stacked,
    Shape,
    SystemFont,
    Glass,
    EnterSends,
    ShowTimes,
    ShowAvatars,
    OpenAtNewest,
    Hourglass,
    ChannelDescription,
    Highlights,
    MentionHue,
    ReplyHue,
    /// Media › Image size.
    ImageSize,
    /// Media › a Custom Image size's Max width.
    MediaMaxWidth,
    /// Media › a Custom Image size's Max height.
    MediaMaxHeight,
    /// Media › Video size.
    VideoSize,
    /// Media › a Custom Video size's Max width.
    VideoMaxWidth,
    /// Media › a Custom Video size's Max height.
    VideoMaxHeight,
    /// Media › Embed size.
    EmbedSize,
    /// Media › a Custom Embed size's Max width.
    EmbedMaxWidth,
    /// Media › a Custom Embed size's Max height.
    EmbedMaxHeight,
    /// Show link previews.
    LinkPreviews,
    /// Media › Animate GIFs and emoji.
    AnimateGifs,
    /// Media › Autoplay videos.
    AutoplayVideos,
    /// Media › Compact videos.
    CompactVideos,
    /// Media › Keep playing when hidden.
    KeepPlaying,
    /// Files › Save media to.
    SaveMediaTo,
    /// System › Close to tray.
    CloseToTray,
    /// System › Start at login.
    StartAtLogin,
    /// System › Start in the tray.
    StartInTray,
    /// Notifications › Tray counter.
    TrayCounter,
    Language,
    ConfirmLinks,
    Trusted,
    /// Trusted domains' field that adds one.
    TrustedAdd,
    /// A trusted domain, by its host's id (`trusted_domains::host_id`).
    TrustedHost(u64),
    /// General › Embedded players.
    Players,
    /// Play videos and music from other sites.
    PlayersOn,
    /// A site on Embedded players' list.
    PlayersSite(papo_sdk_ui::PlayerProvider),
    /// The notes under the sites.
    PlayersNote,
    /// Notifications › Message notifications (`notifications.enabled`).
    MessageNotifications,
    /// Notifications › Notify mentions.
    NotifyMentions,
    /// Notifications › Show the message in the notification.
    ShowMessage,
    /// Notifications › Sound.
    NotificationSound,
    /// The line under the four that says they follow the account.
    FollowsAccount,
    /// Notifications › Channel notifications: the server card.
    ChannelNotifications,
    /// Voice and video's preview of what others see, with Test camera.
    CameraPreview,
    /// Voice and video › Microphone.
    Microphone,
    /// Voice and video › Input volume.
    InputVolume,
    /// Voice and video › Level, with Test microphone.
    MicLevel,
    /// Voice and video › Input mode.
    InputMode,
    /// Voice and video › Automatic sensitivity (with voice activity).
    AutoSensitivity,
    /// Voice and video › Sensitivity (with voice activity, automatic off).
    Sensitivity,
    /// Voice and video › Push to talk key (with push to talk).
    PushToTalkKey,
    /// Voice and video › Release delay (with push to talk).
    ReleaseDelay,
    /// Voice and video › Shortcuts anywhere › Turn the microphone on or off.
    ShortcutMicrophone,
    /// Voice and video › Shortcuts anywhere › Turn the sound on or off.
    ShortcutSound,
    /// Voice and video › Shortcuts anywhere's line: where the keys are set, or why there are
    /// none.
    ShortcutsNote,
    /// Voice and video › Noise suppression.
    NoiseSuppression,
    /// Voice and video › Noise suppression level (when Noise suppression is on).
    NoiseSuppressionLevel,
    /// Voice and video › Echo cancellation.
    EchoCancellation,
    /// Voice and video › Speaker.
    Speaker,
    /// Voice and video › Output volume.
    OutputVolume,
    /// Voice and video › Play a test sound.
    TestSound,
    /// Voice and video › Camera.
    Camera,
    /// Voice and video › Call controls.
    CallControls,
    /// Voice and video › Leaving the call's channel (with the floating pill only).
    LeavingCall,
    /// Voice and video › Join with the microphone off.
    JoinMicOff,
    Connected,
    Reconnect,
    Cache,
    ProfileStorage,
    AttachmentStaging,
    ProviderStorage,
    ClearCache,
    Version,
    Field,
    Strength,
    Grain,
    Directions,
    Slider(ShapeValue),
}

impl RowId {
    /// Its element key, unique in the panel.
    pub(crate) fn key(self) -> String {
        format!("settings-row-{self:?}")
    }
}

/// What a row asks for; the shell applies it (`shell/settings.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Change {
    Theme(Theme),
    Density(Density),
    Switch(RowId, bool),
    Accent(Accent),
    Direction(Direction),
    /// A slider at `value`; `done` when the drag ends or a key moved it,
    /// which saves it.
    Slider {
        row: RowId,
        value: f32,
        done: bool,
    },
    /// The colour field's colours, strength aside.
    Colours(colour_field::ColourChange),
    /// A hue swatch picked, in OKLCH degrees.
    Hue(RowId, f32),
    /// Image size's, Video size's or Embed size's menu.
    MediaSize(SizeSetting),
    /// Language's menu.
    Language(Language),
    /// Presence's menu.
    Presence(Presence),
    /// Keep playing when hidden's menu.
    KeepPlaying(crate::keep_playing::KeepPlaying),
    /// Compact videos' menu.
    CompactVideos(crate::compact_videos::CompactVideos),
    /// Noise suppression level's menu.
    NoiseSuppressionLevel(papo_sdk::NoiseSuppressionLevel),
    /// Call controls' menu.
    CallControls(crate::voice_settings::CallControls),
    LeavingCall(crate::voice_settings::LeavingShows),
    /// Input mode's menu.
    InputMode(papo_sdk::InputMode),
}

impl Change {
    /// The row it belongs to, for its danger line.
    pub(crate) fn row(&self) -> RowId {
        match self {
            Change::Theme(_) => RowId::Theme,
            Change::Density(_) => RowId::Density,
            Change::Switch(row, _) | Change::Slider { row, .. } | Change::Hue(row, _) => *row,
            Change::Accent(_) => RowId::Accent,
            Change::Direction(_) => RowId::Directions,
            Change::Language(_) => RowId::Language,
            Change::MediaSize(size) => size.media().row(),
            Change::Presence(_) => RowId::Presence,
            Change::KeepPlaying(_) => RowId::KeepPlaying,
            Change::CompactVideos(_) => RowId::CompactVideos,
            Change::NoiseSuppressionLevel(_) => RowId::NoiseSuppressionLevel,
            Change::CallControls(_) => RowId::CallControls,
            Change::LeavingCall(_) => RowId::LeavingCall,
            Change::InputMode(_) => RowId::InputMode,
            Change::Colours(_) => RowId::Field,
        }
    }
}
