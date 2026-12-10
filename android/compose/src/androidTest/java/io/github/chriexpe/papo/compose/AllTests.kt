package io.github.chriexpe.papo.compose

import org.junit.runner.RunWith
import org.junit.runners.Suite

@RunWith(Suite::class)
@Suite.SuiteClasses(
    LinkRecoveryTest::class,
    AccountEntryUiTest::class,
    SdkShellUiTest::class,
    AccountSettingsUiTest::class,
    ProfileActionsUiTest::class,
    SdkNotificationUiTest::class,
    ExploreUiTest::class,
    CoreBridgeTest::class,
    ChatStatePublicationTest::class,
    MediaEditorTest::class,
    NotificationTest::class,
    MessageGroupsTest::class,
    ConversationMarkersTest::class,
    StateMachineRegressionTest::class,
    MessagePresentationTest::class,
    SearchEditorTest::class,
    MediaCacheTest::class,
    MediaNetworkTest::class,
    AttachmentDraftTest::class,
    AudioWaveformTest::class,
    ExpressionLibraryTest::class,
    ComposerDraftTest::class,
    ComposerMarkdownTest::class,
    ComposerSuggestionsTest::class,
    UnicodeEmojiCatalogStateTest::class,
    PickerHeightTest::class,
    PickerHeightStateTest::class,
    MarkdownTest::class,
    MessageLinksTest::class,
    MediaLifecycleTest::class,
    ProviderPlayerTest::class,
    EmbedPresentationTest::class,
    AccountAppearanceTest::class,
    PapoUiTest::class,
)
class AllTests
