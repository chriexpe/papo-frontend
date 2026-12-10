package io.github.chriexpe.papo.compose

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import dev.chrisbanes.haze.HazeState
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/** Original native controls must not turn missing block evidence into permission to start a DM. */
class ProfileActionsUiTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun resources() {
        AppLanguage.update(InstrumentationRegistry.getInstrumentation().targetContext)
    }

    @Test
    fun profileKeepsOriginalActionsVisibleButWaitsForConfirmedBlockEvidence() {
        val blocked = mutableStateOf<Boolean?>(null)
        val canMessage = mutableStateOf(true)
        var opened = 0
        compose.setContent {
            MaterialTheme {
                CompositionLocalProvider(LocalHaze provides HazeState()) {
                    NativeUserProfileSheet(
                        server =
                            NativeProfileDisplay(
                                account = "original-owner",
                                me = "self",
                                person = NativeProfilePerson("Person", "person", "unknown"),
                                profile = null,
                                blocked = blocked.value,
                                connection = "unknown",
                                canResetPasswords = false,
                            ),
                        id = "person",
                        onDismiss = {},
                        onMessage = { opened++ },
                        onLoad = {},
                        nameColor = Color.Black,
                        avatar = {},
                        banner = {},
                        blockPerson = {},
                        recoveryLink = {},
                        canMessage = canMessage.value,
                    )
                }
            }
        }
        val message = ui(R.string.message_person, "@person")
        compose.onNodeWithText(message).performScrollTo().assertIsNotEnabled()
        compose.onNodeWithTag("profile-block-person").assertIsNotEnabled()
        compose.runOnIdle { blocked.value = false }
        compose.onNodeWithText(message).performClick()
        compose.runOnIdle {
            assertEquals(1, opened)
            canMessage.value = false
        }
        compose.onNodeWithText(message).assertIsNotEnabled()
        compose.runOnIdle { blocked.value = true }
        compose.onNodeWithText(message).assertDoesNotExist()
        compose.onNodeWithTag("profile-block-person").assertIsEnabled()
    }
}
