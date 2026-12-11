package io.github.chriexpe.papo.compose

import org.junit.runner.RunWith
import org.junit.runners.Suite

@RunWith(Suite::class)
@Suite.SuiteClasses(
    ConversationMarkersTest::class,
    StateMachineRegressionTest::class,
    AudioWaveformTest::class,
    ComposerMarkdownTest::class,
    PickerHeightTest::class,
    PickerHeightStateTest::class,
    MediaLifecycleTest::class,
    ProviderPlayerTest::class,
    PapoUiTest::class,
)
class AllTests
