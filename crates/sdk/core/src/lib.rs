//! Client, account sessions, authentication, reconnect policy and durable device state.
//! Wire transport belongs to `papo-api`; UI projections and platform integration live above this crate.

mod activity;
pub use activity::{ActivitySnapshot, Presence, PresenceMap, PresenceStatus, Typing};
mod account;
mod account_cache;
mod auth;
mod badges;
pub use badges::{BadgesSnapshot, ChannelBadges};
mod background;
pub use background::{
    BackgroundAccountResult, BackgroundCancellation, BackgroundOutcome, BackgroundReport,
    InteractiveSyncGuard,
};
mod calls;
mod nickname;
pub use calls::{
    ActiveCallLease, AudioDeviceKind, AudioProcessing, AudioRoute, AudioSource, AudioTarget,
    CallAttemptId, CallConfig, CallEndReason, CallEnding, CallError, CallHandle, CallParticipant,
    CallPhase, CallSettings, CallSnapshot, CallWarning, Calls, CameraFacing, CameraFailure,
    CameraTransmission, CaptureState, ClientCallStatus, ConnectionMetrics, ConnectionQuality,
    FallbackReason, IceServerConfig, InitialMediaSettings, InputMode, InputSettings, LocalAudio,
    LocalVolumes, MAX_LOCAL_VOLUME_PERCENT, MAX_PLAYBACK_GAIN_PERCENT, MAX_RELEASE_DELAY_MS,
    MEDIA_REPORT_CHANNEL_CAPACITY, MIN_SENSITIVITY_DBOV, MediaCommand, MediaEngineFactory,
    MediaFatalError, MediaLease, MediaLeaseError, MediaReport, MediaReportKind, MediaReportSink,
    MediaReportSinkError, MediaStartError, MediaStartFuture, MediaTransportState, MediaWarning,
    MicGate, MicTransmission, NoiseSuppressionLevel, ParticipantPlayback, PlaybackSettings,
    Publishing, PushToTalkSource, RoomMember, RoomsSnapshot, SCREEN_AUDIO_SLOTS, ScreenShareEnd,
    ScreenSource, ScreenTransmission, SendAdaptation, Sends, SpeakingState, VideoBinding,
    VideoCodec, VideoDestination, VideoDestinationId, VideoKind, VideoRouteFence, VideoSlotBinding,
    VideoTarget, VoiceDeviceState, VoiceErrorCode, VoiceErrorDisposition, VoiceRoom,
    classify_voice_error, is_fatal_voice_code,
};
#[cfg(any(test, feature = "test-support"))]
pub use calls::{FakeMediaFactory, FakeMediaLeaseHandle, FakeStartBehavior, FakeVideoDestination};
pub use nickname::is_stated as nickname_is_stated;
mod client;
mod client_error;
mod client_handle;
mod client_removal;
mod connection;
mod connection_driver;
mod discovery;
mod provisioning;
pub use provisioning::{
    CreateServerRequest, CreateServerResponse, ServerSetup, ServerSetupError, ServerSetupOutcome,
    ServerSetupResult, SetupCredentialCleanup,
};
mod disk_budget;
mod generation;
pub use discovery::{AddedServer, DiscoveryFailure, MAX_ICON_BYTES, ServerDiscovery, ServerIcon};
pub use disk_budget::{DiskBudget, DiskError, DiskFault, DiskReport, DiskStatus};
mod emoji_catalog;
pub use emoji_catalog::{
    CustomEmoji, EmojiCatalog, EmojiCatalogError, EmojiCatalogService, EmojiCatalogUpdate,
    MAX_CUSTOM_EMOJI,
};
mod expressions;
pub use expressions::{
    CatalogPage, ExpressionError, ExpressionService, ExpressionSnapshot, Gif, GiphyConfig, Sticker,
    MAX_OWNED_GIF_FAVORITES, OwnedGif, OwnedGifError, OwnedGifSource, RecentGif,
};
pub use expressions::{ExpressionFault, ExpressionUpdate};
mod media;
pub use media::{
    EmojiMetadata, EmojiPage, MediaData, MediaError, MediaRange, MediaSave, MediaService,
    MediaSource, MediaStream, SaveFailure, SaveProgress, SaveState, SaveTarget,
};
mod av_containers;
mod history;
mod images;
mod media_export;
pub use history::{
    HistoryBudget, HistoryChunk, HistoryClosedReason, HistoryCoverage, HistoryDiagnostics,
    HistoryError, HistoryGap, HistoryHandle, HistoryMessageObserver, HistoryPage, HistoryRange,
    HistorySnapshot, HistorySource, HistorySubscription, HistoryUpdate, HistoryWork,
    InvalidMessageKey, LocatedMessage, MessageKey, MessageLocator, ResolvedKey, authored_by_other,
    parse_message_timestamp_us,
};
pub use papo_api::media::MediaError as ApiMediaError;
pub use papo_api::wire::Message;
pub use papo_api::{
    Error as ApiError, HistoryCursor, HistoryOrder, HistoryQuery, ProblemKind as ApiProblemKind,
    Uuid,
};
mod observable;
pub mod operations;
pub use operations::{OperationError, OperationReceipt, Operations, RefreshFault, RefreshStatus};
mod outgoing;
pub use av_containers::{
    AvError, MediaContainer, MediaInfo, TrimGrid, TrimRange, UnsupportedMedia,
};
pub use media_export::{
    AudioCoding, AudioFacts, Chroma, EncodeSettings, ExportCapabilities, ExportFailure, ExportJob,
    ExportKind, ExportProgress, ExportStop, ExportedFile, FrameCap, FrameRate,
    MAX_EXPORT_WORK_BYTES, MAX_KEYFRAMES, MediaExporter, MediaFacts, ProbedContainer, VideoCoding,
    VideoFacts, VideoRate,
};
pub mod video_plan;
pub use images::{
    Anonymize, AttachmentEdit, CropRect, FixedImage, FrameRateChoice, ImageError, ImageFormat,
    ImageInfo, NAME_LENGTH, SizeChoice, TrimCut, UnsupportedFormat, random_attachment_name,
};
pub use outgoing::OutgoingFault;
pub use outgoing::{
    AdmissionFailure, AdmissionOutcome, AttachmentInspection, AttachmentProgress, ComposerDraft,
    Draft, DraftBody, MessageTarget, Operation, OperationFailure, OperationKind, OperationState,
    OutgoingAttachment, OutgoingAttachmentContent, OutgoingError, OutgoingMessage, OutgoingService,
    OutgoingSnapshot, PendingAttachment, PreparationSteps, PreparedAttachment, RetryDecision,
    StagedAttachment, StagingFailure, StagingStop, UploadProgress,
};
pub use outgoing::{
    CompletedRecording, DiscardReason, RECORDING_LEVELS, RecorderEnd, RecorderFailure,
    RecorderLease, RecorderRefusal, RecorderSettings, RecordingAbandoned, RecordingEnd,
    RecordingError, RecordingFailure, RecordingId, RecordingSink, RecordingState, VoiceRecorder,
    VoiceRecording, VoiceRecordingRequest,
};
pub use outgoing::{ExportError, ExportInspection, PreparedReport};
#[cfg(feature = "test-support")]
pub use outgoing::{
    FakeRecording, FakeVoiceRecorder, SinkEnding, SinkProbe, StartGate, recording_sink,
};
pub use outgoing::{
    MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS_PER_MESSAGE, MAX_EDITABLE_VIDEO_BYTES,
    MAX_EMOJI_PER_MESSAGE, MAX_MESSAGE_ATTACHMENT_BYTES,
};
pub use papo_api::wire::{
    EmbedInput, EmbedInputAuthor, EmbedInputFieldsItem, EmbedInputFooter, EmbedMediaInput,
};
pub use video_plan::{Expected, ExportPlan, ExportRefusal, ExportStep};
mod catch_up;
mod catch_up_cleanup;
mod catch_up_history;
mod catch_up_position_store;
mod catch_up_spans;
mod catch_up_store;
pub mod mentions;
pub use mentions::{
    DecodedMentions, MentionBinding, MentionTarget, MentionToken, contains_everyone_mention,
    contains_user_mention, decode_mentions_for_editing, encode_mentions_with_bindings,
    encode_user_mention, extract_user_mentions, parse_user_mention, scan_mentions,
};
mod inline_avatar;
pub mod permissions;
mod private_fs;
pub use inline_avatar::{InlineAvatarError, inline_avatar};
mod profiles;
mod read_points;
mod reading;
mod riff;
pub use catch_up::{
    CatchUpSnapshot, CatchUpView, ReadingPosition, ReadingPositionsSnapshot, VisibilityContinuity,
};
pub use reading::{ReadState, ReadingError, ReadingObserver, ReadingSnapshot, UnreadCount};
mod reconcile;
mod reconcile_event;
mod reconcile_fetch;
mod resource_admission;
mod resource_commit;
pub use resource_admission::{AdmissionDiagnostics, AdmissionFault, DroppedRow, ResourceRejection};
mod resources;
pub use account_cache::{AccountCache, AccountCaches, CacheError, CacheResource};
pub use papo_api::wire::{
    Attachment, ChangePasswordRequest, Channel, DirectConversation, DropConnectionRequest, Embed,
    EmbedAuthor, EmbedField, EmbedFooter, EmbedMedia, ExternalAuthor, LoginRequest,
    LoginServerRequest, PasswordResetConsumeRequest, RegisterRequest, RegisterResponse, Role, RoleSummary,
    SearchResult, UserProfile, UserSummary,
};
pub use read_points::ServerReadPoint;
pub use resources::{
    BackendMode, ChannelKind, ChannelRecord, DirectRecord, EntityTable, MessageHead, Overwrite,
    OverwriteKey, ProfileRecord, ResourceIds, ResourceSnapshot, ResourceTable, RoleFlags,
    RoleRecord, ServerRecord, SnapshotRows, UserRecord,
};
mod notifications;
use auth::admission as scoped_request;
pub use notifications::{
    AccountNotifications, ChannelMute, ChannelNotificationMode, InboxCursor, InboxPage,
    NotificationDelivery, NotificationDiagnostics, NotificationError, NotificationPreview,
    NotificationRecord, NotificationSender, NotificationService, NotificationSettings,
    NotificationSettingsSubscription, NotificationStatus, NotificationTarget, PushDevice,
    PushRegistration,
};
mod search;
pub use search::{
    DateOrder, DateWords, DetachedMessageRequest, DetachedMessageSource, DetachedMessageUpdate,
    FilterValue, HasKind, LocalDays, MAX_SEARCH_BYTES, MAX_SEARCH_CANDIDATES, SearchCalendar,
    SearchCursor, SearchDate, SearchDraft, SearchError, SearchFilter, SearchHit, SearchKeyword,
    SearchNames, SearchPage, SearchProblem, SearchQuery, SearchRequestHandle, SearchScope,
    SearchTarget, parse_search_date,
};
mod session;
mod session_pool;

pub use auth::{AuthFailure, AuthService, AuthState};
pub use client::{Client, ClientConfig};
pub use client_error::ClientError;
pub use client_handle::{ClientHandle, RegistrySnapshot};
pub use connection::{
    Backoff, ConnectionState, ConnectionStatus, Jitter, RoundTrip, RuntimeJitter,
};
pub use generation::{Generated, Generation};
pub use session::{Session, SessionEventError, SessionEvents};
mod data_root;
mod last_place;
mod registry;
mod registry_record;
pub mod removal;
mod rotation_marker;
pub mod secret;
mod server;
mod state_schema;
mod storage;
mod storage_error;
mod wall_clock;
pub use wall_clock::{SystemClock, WallClock, WallSleep};

pub use storage::{Storage, StorageConfig, StorageShutdown};
pub mod storage_worker;

#[cfg(test)]
mod client_lifecycle_tests;
#[cfg(all(test, target_os = "linux"))]
mod crash_tests;
#[cfg(test)]
mod registry_tests;
#[cfg(test)]
mod removal_credential_tests;
#[cfg(test)]
mod removal_state_tests;
#[cfg(test)]
mod removal_tests;
#[cfg(test)]
mod storage_lifecycle_tests;
#[cfg(test)]
mod storage_tests;

pub use account::AccountId;
pub use data_root::DataRoot;
pub use last_place::{LastChannel, LastConversation, LastPlace, RememberedPlace};
pub use registry::Registry;
pub use registry_record::{SavedAccount, SavedServer, UnixMicros};
pub use server::{InvalidServerId, ServerAddress, ServerAddressError, ServerId};
pub use storage_error::StorageError;

#[cfg(feature = "test-support")]
pub use av_containers::inspect_media_bytes;
#[cfg(feature = "test-support")]
pub use media_export::{FakeJob, FakeMediaExporter};
#[cfg(feature = "test-support")]
pub use outgoing::{OutgoingDispatchPhase, OutgoingDispatchProbe};
