//! Observable Papo UI services belong here; transport and durable state belong to `papo-sdk`.
//! Platform widgets, navigation and translated text belong to client applications.

/// Public SDK capabilities used by thin consumers alongside the shared UI projections.
/// Reexporting the owner avoids a competing facade or direct transport dependency in bindings.
pub use papo_sdk as sdk;

mod administration_webhooks;
pub use administration_webhooks::webhook_post_url;
mod administration_channels;
pub use administration_channels::{
    ChannelMoveGroup, NewChannelRoleAccess, channel_move_group, new_channel_role_access,
};
mod administration_audit;
pub use administration_audit::{
    AuditPeriod, administration_audit_involves, administration_audit_request,
    administration_person_matches, administration_search_fold,
};
mod administration_text;
pub use administration_text::{
    AdministrationText, CHANNEL_NAME_MAX_CHARS, CHANNEL_TOPIC_MAX_CHARS, ROLE_COLOUR_MAX_CHARS,
    ROLE_NAME_MAX_CHARS, SERVER_NAME_MAX_CHARS, WEBHOOK_DISPLAY_NAME_MAX_CHARS,
    WEBHOOK_NAME_MAX_CHARS, typed_role_colour,
};
mod avatar;
pub use avatar::AvatarOwner;
mod attachment_kind;
pub use attachment_kind::{AttachmentKind, MAX_PICTURE_BYTES};
mod attachment_preview;
pub use attachment_preview::{ATTACHMENT_PREVIEW_HEAD_BYTES, classify_attachment_preview};
mod hidden_attachment;
mod moderation;
pub use hidden_attachment::hidden_until_revealed;
pub use moderation::Moderation;
mod audit_events;
pub use audit_events::{AccountPart, AuditDeed, AuditEvent, AuditFamily, Change};
mod waveform;
pub use waveform::{
    AUDIO_FILE_BARS, DEFAULT_CACHE_ENTRIES, MAX_AHEAD_DURATION_MS, WINDOWS, Waveform,
    WaveformBuilder, WaveformCache, WaveformKey,
};
mod gif_favorite;
mod owned_gif_candidate;
pub use owned_gif_candidate::{OwnedGifCandidate, owned_gif_candidates};
mod hex_colour;
pub use gif_favorite::{favorite_gif, favorite_gif_of};
mod embed_authoring;
pub use embed_authoring::{
    EmbedEditComponent, EmbedEditError, EmbedEditField, EmbedEditMedia, editable_custom_embeds,
};
mod link_preview;
pub use link_preview::{
    CardField, CardPicture, CardVideo, LinkCard, LinkPreview, MAX_FIELDS, MAX_PREVIEWS, PageLink,
    PreviewMedia, UNSIZED_PICTURE_ASPECT, card_box, hides_text, link_previews, preview,
};
mod provider_player;
pub use provider_player::{PLAYER_ASPECT, PlayerKind, PlayerProvider, ProviderPlayer};
mod media_box;
mod media_cache;
pub use media_box::{
    ALBUM_CELLS, ALBUM_GAP_PT, AlbumCell, AlbumLayout, CUSTOM_HEIGHT_PT, CUSTOM_STEP_PT,
    CUSTOM_WIDTH_PT, DIALOG_HEIGHT_SHARE, EMBED_CUSTOM_HEIGHT_PT, EmbedSizeSetting,
    HOST_HEIGHT_SHARE, MediaBounds, MediaBox, MediaFit, MediaSize, MediaSizeSetting, aspect_of,
    media_box, needed_long_px, sharp_enough,
};
pub use media_cache::clear_signed_in_media_cache;
mod message_actions;
mod message_presentation;
pub use message_presentation::{MessagePresentation, message_presentation};
pub mod message_content;
pub use message_actions::{
    DeleteAs, EditTarget, MessageActions, PinChange, message_actions, newest_editable, pinned,
};
mod pins;
pub use pins::{ChannelPins, PinsEvent, PinsStream, PinsSubscription};
mod reactions;
pub use reactions::{
    DEFAULT_QUICK_REACTIONS, ReactionChip, Reactor, ReactorPageRefused, Reactors, quick_reactions,
    reaction_chips, unresolved_reactions,
};
mod message_attention;
pub use message_attention::{Attention, attention};
mod emoji_suggestions;
mod emoji_usage;
mod mention_suggestions;
mod unicode_emoji;
pub use emoji_suggestions::{EmojiQuery, EmojiSuggestion, emoji_query, emoji_search};
pub use emoji_usage::{emoji_used, frequent_emoji};
pub use unicode_emoji::{
    EmojiCategory, EmojiLanguage, UnicodeEmoji, fold as fold_emoji_query, unicode_emoji,
    unicode_emoji_in, unicode_emoji_of,
};
mod message_snippet;
pub use mention_suggestions::{
    MAX_MENTION_SUGGESTIONS, MentionQuery, MentionSuggestion, display_name, mention_query,
    mention_suggestions,
};
pub use message_snippet::{Snippet, SnippetPart, snippet};
mod notification_text;
pub use notification_text::{NotificationPlace, NotificationText, notification_text};
pub mod operations;
pub use operations::{OperationService, ReactionService};
mod search;
pub use search::{
    DateSuggestion, MAX_SEARCH_SUGGESTIONS, SearchCount, SearchPageRefused, SearchResultItem,
    SearchResults, SearchService, SearchSubscription, SearchSuggestion, SearchUpdate, SearchWindow,
    SuggestedValue, localize_search, search_candidates, search_date_suggestions,
    search_offered_filters, search_suggestions,
};
mod notifications;
pub use notifications::{AccountInbox, NotificationClient, NotificationItem};
mod activity;
mod calls;
mod expressions;
pub use activity::{
    AccountActivity, ActivityService, ActivitySubscription, PresenceMark, TypingItem,
};
pub use calls::{
    ActiveCallView, CallParticipantItem, CallParticipantKey, CallService, CallSlots,
    CallSubscription, CallView, ClientCall, ClientCallService, ClientCallSubscription, Contender,
    MAX_RECENT_TALKERS, ParticipantVideoBinding, Placed, RECENT_TALKER_WINDOW, RoomParticipantItem,
    SLOT_SWAP_HOLD, SlotKind, Spoke, Spotlight, TALKING_RING_HOLD, Talkers, TileKey,
    VOICE_SLOT_HOLD, VoiceCapability, VoiceHold, VoiceRoomView, voice_hold,
};
pub use expressions::{
    ExpressionId, ExpressionItem, ExpressionLibraryService, ExpressionLibrarySubscription,
    ExpressionLibraryUpdate, ExpressionLibraryView,
};
mod account_capabilities;
mod capabilities;
pub use account_capabilities::{AccountCapabilitySubscription, AccountCapabilityView};
pub use capabilities::{
    AuthorIdentity, CapabilityService, CapabilitySubscription, CapabilityView, ChannelCapabilities,
    ServerCapabilities, capabilities,
};
mod direct_candidates;
mod direct_messages;
pub use direct_candidates::{DirectCandidate, direct_candidates};
mod jump_targets;
pub use direct_messages::{
    DirectMessageId, DirectMessageItem, DirectMessageService, DirectMessageSubscription,
    DirectMessageUpdate,
};
pub use jump_targets::{JumpKind, JumpTarget, MAX_JUMP_TARGETS, jump_targets};
mod channel_list;
mod channel_projection;
mod channel_reading;
mod member_group_changes;
mod member_groups;
pub use member_group_changes::{
    MemberGroupChanges, MemberGroupKind, MemberGroupSnapshot, MemberGroupUpdate,
};
mod outgoing_list;
pub use outgoing_list::{OutgoingListService, OutgoingListSubscription, OutgoingListUpdate};
mod people;
mod resource_list;
pub use member_groups::{ListedMember, MemberGroups, MemberGroupsSubscription, MemberListing};
pub use people::{MemberItem, PeopleService, ProfileItem, RoleLabel, person, requested_profile};
pub use resource_list::{PeopleListSubscription, PeopleListUpdate};
mod content_cache;
mod list_diff;
mod list_subscription;
mod registry_projection;
mod server_badges;
mod server_list;
mod server_metadata;
mod shared_list_diff;
pub use server_badges::{
    AccountBadges, BadgeAggregate, ServerBadgesSnapshot, ServerBadgesStream,
    ServerBadgesSubscription, ServerBadgesUpdate,
};
pub use server_metadata::{ServerMetadataService, ServerMetadataSubscription, ServerMetadataView};
mod local_sample;
mod timeline;
mod timeline_arrivals;
mod timeline_item;
mod timeline_reading;
mod timeline_seek;
mod timeline_window;
pub use local_sample::{LocalSampleLine, LocalSampleReply, local_sample_items};

pub use papo_sdk::VisibilityContinuity;
pub use timeline::{
    Timeline, TimelineConfig, TimelineError, TimelineEvent, TimelinePage, TimelineStream,
    TimelineSubscription, TimelineUpdate,
};
pub use timeline_arrivals::TimelineArrivals;
pub use timeline_item::{
    ReplyOriginal, TimelineDirection, TimelineItem, UtcOffset, UtcOffsetProvider,
};
pub use timeline_reading::{
    TimelineCatchUp, TimelineReadingEvent, TimelineReadingState, TimelineReadingStream,
    TimelineReadingSubscription,
};
pub use timeline_seek::CatchUpSeek;

pub use channel_list::{
    ChannelListItem, ChannelListService, ChannelListStream, ChannelListSubscription,
    ChannelListUpdate,
};
pub use server_list::{
    AccountListStream, AccountListSubscription, AccountListUpdate, ServerListService,
    ServerListSnapshot, ServerListStream, ServerListSubscription, ServerListUpdate, shown_account,
    shown_account_by,
};
