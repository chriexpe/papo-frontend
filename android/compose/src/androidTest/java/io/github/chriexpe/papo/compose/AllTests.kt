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
    AdministrationUiTest::class,
    ExploreUiTest::class,
    SdkNotificationUiTest::class,
    NotificationTest::class,
    MessageGroupsTest::class,
    ConversationMarkersTest::class,
    HistoryPrefetchTest::class,
    NativeComposerUiTest::class,
    NativeGestureUiTest::class,
    NativeMessageUiTest::class,
    NativePickerUiTest::class,
    SearchEditorTest::class,
    AudioWaveformTest::class,
    ComposerDraftTest::class,
    ComposerMarkdownTest::class,
    ComposerSuggestionsTest::class,
    PickerHeightTest::class,
    PickerHeightStateTest::class,
    MarkdownTest::class,
    MessageLinksTest::class,
    MediaLifecycleTest::class,
    ProviderPlayerTest::class,
    EmbedPresentationTest::class,
    AccountAppearanceTest::class,
)
class AllTests
