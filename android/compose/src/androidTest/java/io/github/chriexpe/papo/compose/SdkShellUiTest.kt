package io.github.chriexpe.papo.compose

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChatBubbleOutline
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import com.papo.sdk.generated.*
import dev.chrisbanes.haze.HazeState
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/** Exercises the original controls directly, without a replacement app or fake SDK service. */
class SdkShellUiTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun resources() {
        AppLanguage.update(InstrumentationRegistry.getInstrumentation().targetContext)
    }

    @Test
    fun sharedLowerBoundStaysVisibleAndChannelTapDiffersFromLongPress() {
        val actions = mutableListOf<String>()
        val muted = mutableStateOf<Boolean?>(null)
        val channel =
            FfiChannelItem(
                id = "channel",
                name = "General",
                kind = FfiChannelKind.TEXT,
                position = null,
                parentId = null,
                topic = "Conversation topic",
                createdAt = null,
                notificationSettings = null,
                unread = null,
                badges = FfiChannelBadges(null, FfiUnreadCount.AtLeast(2uL), false),
            )
        compose.setContent {
            MaterialTheme {
                SdkChannelItem(
                    channel,
                    muted.value,
                    { actions += "open" },
                    { actions += "options" },
                )
            }
        }
        compose.onNodeWithText("2+").assertExists()
        compose.onNodeWithText("General").performClick()
        compose.onNodeWithText("General").performTouchInput { longClick() }
        compose.runOnIdle { assertEquals(listOf("open", "options"), actions) }
        compose.runOnIdle { muted.value = true }
        compose.onNodeWithContentDescription(ui(R.string.channel_muted_state)).assertExists()
        compose.onNodeWithText("2+").assertDoesNotExist()
    }

    @Test
    fun missingGlobalTotalShowsNoInventedNumberAndKeepsTheOriginalDestination() {
        val count = mutableStateOf<Int?>(null)
        var opened = 0
        compose.setContent {
            MaterialTheme {
                CompositionLocalProvider(LocalHaze provides HazeState()) {
                    GlobalAction(
                        ui(R.string.direct_messages),
                        Icons.Outlined.ChatBubbleOutline,
                        count.value,
                        { opened++ },
                    )
                }
            }
        }
        compose.onNodeWithText("0").assertDoesNotExist()
        compose.onNodeWithText(ui(R.string.direct_messages)).performClick()
        compose.runOnIdle {
            assertEquals(1, opened)
            count.value = 3
        }
        compose.onNodeWithText("3").assertExists()
    }

    @Test
    fun serverOverflowRetainsTheOriginalForgetActionAndClosesTheMenu() {
        var forgotten = 0
        compose.setContent {
            MaterialTheme {
                SdkServerEntryActions(FfiSavedServer("server", "", 0L), "Community", true) {
                    forgotten++
                }
            }
        }
        compose
            .onNodeWithContentDescription(ui(R.string.server_actions_named, "Community"))
            .performClick()
        compose.onNodeWithText(ui(R.string.forget_server)).assertExists().performClick()
        compose.runOnIdle { assertEquals(1, forgotten) }
        compose.onNodeWithText(ui(R.string.forget_server)).assertDoesNotExist()
    }

    @Test
    fun globalDirectRowKeepsItsServerCaptionAvatarAndSeparateTapDestinations() {
        val actions = mutableListOf<String>()
        val direct =
            FfiDirectMessageItem(
                FfiAccountId("server", "account"),
                "conversation",
                1uL,
                "peer",
                "member",
                "Member",
                "1970-01-01T00:00:00Z",
            )
        compose.setContent {
            MaterialTheme {
                SdkDirectRow(
                    direct,
                    FfiChannelBadges(null, FfiUnreadCount.AtLeast(4uL), true),
                    MaterialTheme.colorScheme.onSurface,
                    avatar = { Text("Member picture", it) },
                    onOpen = { actions += "conversation" },
                    onProfile = { actions += "profile" },
                    onOptions = { actions += "options" },
                    server = "Community",
                )
            }
        }
        compose.onNodeWithText("Community").assertExists()
        compose.onNodeWithText("4+").assertExists()
        compose.onNodeWithText("Member picture").performClick()
        compose.onNodeWithText("Member", substring = false).performClick()
        compose.onNodeWithText("Member", substring = false).performTouchInput { longClick() }
        compose.runOnIdle { assertEquals(listOf("profile", "conversation", "options"), actions) }
    }
}
