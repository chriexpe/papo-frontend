package io.github.chriexpe.papo.compose

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import dev.chrisbanes.haze.HazeState
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/** The real sessionless Explore graph and shared parser, without a fake account or service. */
class ExploreUiTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun resources() {
        AppLanguage.update(InstrumentationRegistry.getInstrumentation().targetContext)
    }

    @Test
    fun originalChannelListOpensTheLocalConversationAndBackReturnsToTheList() {
        var openedServers = 0
        compose.setContent {
            MaterialTheme {
                CompositionLocalProvider(LocalHaze provides HazeState()) {
                    SdkExploreDemo(onBack = {}, onServers = { openedServers++ })
                }
            }
        }
        compose.onNodeWithTag("server-header-name").assertTextEquals("Papo")
        compose.onNodeWithTag("explore-channel-general").performTouchInput { click() }
        compose.onNodeWithTag("explore-conversation").assertExists()
        compose.onNodeWithTag("channel-header").assertExists()
        compose.onNodeWithContentDescription(ui(R.string.back_to_conversations)).performClick()
        compose.onNodeWithTag("explore-conversation").assertDoesNotExist()
        compose.onNodeWithTag("explore-channel-general").assertExists()
        compose.onNodeWithText(uiLabel("Direct")).performClick()
        compose.onNodeWithTag("explore-dm-ana").performClick()
        compose.onNodeWithTag("explore-conversation").assertExists()
        compose.onNodeWithContentDescription(ui(R.string.back_to_conversations)).performClick()
        compose.onNodeWithText(uiLabel("Servers")).performClick()
        compose.runOnIdle { assertEquals(1, openedServers) }
    }

    @Test
    fun nativeEditorSurvivesRecreationAndChannelReturnButUnavailableSendCreatesNoRow() {
        val restoration = StateRestorationTester(compose)
        restoration.setContent {
            MaterialTheme {
                CompositionLocalProvider(LocalHaze provides HazeState()) {
                    SdkExploreDemo(onBack = {}, onServers = {})
                }
            }
        }
        compose.onNodeWithTag("explore-channel-general").performTouchInput { click() }
        compose.onNodeWithTag("composer-input").performTextInput("Local preview draft")
        restoration.emulateSavedInstanceStateRestore()
        compose.onNodeWithTag("composer-input").assertTextContains("Local preview draft")
        compose.onNodeWithContentDescription(ui(R.string.back_to_conversations)).performClick()
        compose.onNodeWithTag("explore-channel-general").performTouchInput { click() }
        compose.onNodeWithTag("composer-input").assertTextContains("Local preview draft")
        compose.onNodeWithContentDescription(ui(R.string.send_message)).performClick()
        compose.onNodeWithTag("explore-send-gap").assertExists()
        compose.onNodeWithTag("composer-input").assertTextContains("Local preview draft")
        compose.onAllNodesWithText("Local preview draft", substring = false).assertCountEquals(1)
    }
}
