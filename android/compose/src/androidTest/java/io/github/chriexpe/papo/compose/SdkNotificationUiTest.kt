package io.github.chriexpe.papo.compose

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import com.papo.sdk.generated.*
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/** Original popup/inbox controls with explicit shared evidence, without a substitute client. */
class SdkNotificationUiTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun resources() {
        AppLanguage.update(InstrumentationRegistry.getInstrumentation().targetContext)
    }

    private fun channel() =
        FfiChannelItem(
            id = "channel",
            name = "General",
            kind = FfiChannelKind.TEXT,
            position = null,
            parentId = null,
            topic = null,
            createdAt = null,
            notificationSettings = null,
            unread = null,
            badges = null,
        )

    @Test
    fun committedMuteRemainsVisibleUntilSharedRetirementAndReadGapKeepsTheSheetOpen() {
        val busy = mutableStateOf(true)
        val error = mutableStateOf("")
        var unmuted = 0
        var dismissed = 0
        compose.setContent {
            MaterialTheme {
                SdkChannelActionsForm(
                    channel(),
                    "only_mentions",
                    FfiChannelMute.Until(1L),
                    true,
                    busy.value,
                    true,
                    error.value,
                    "",
                    {},
                    {},
                    { unmuted++ },
                    { error.value = ui(R.string.sdk_notification_channel_read_gap) },
                    { dismissed++ },
                )
            }
        }
        compose.onNodeWithTag("channel-unmute").assertExists().assertIsNotEnabled()
        compose.onNodeWithTag("channel-mute-900000").assertDoesNotExist()
        compose.runOnIdle { busy.value = false }
        compose.onNodeWithTag("channel-mark-read").performClick()
        compose.onNodeWithText(ui(R.string.sdk_notification_channel_read_gap)).assertExists()
        compose.onNodeWithTag("channel-actions").assertExists()
        compose.onNodeWithTag("channel-unmute").performClick()
        compose.runOnIdle {
            assertEquals(0, dismissed)
            assertEquals(1, unmuted)
        }
    }

    @Test
    fun unavailablePolicyDoesNotInventAMentionsSelection() {
        val known = mutableStateOf(false)
        val chosen = mutableListOf<String>()
        compose.setContent {
            MaterialTheme {
                SdkChannelActionsForm(
                    channel(),
                    if (known.value) "only_mentions" else null,
                    null,
                    true,
                    false,
                    known.value,
                    "",
                    "",
                    { chosen += it },
                    {},
                    {},
                    {},
                    {},
                )
            }
        }
        compose.onNodeWithTag("channel-policy-menu").performClick()
        compose.onNodeWithText(ui(R.string.all_messages)).assertIsNotEnabled()
        compose.onAllNodes(isSelectable()).assertCountEquals(3)
        compose.onAllNodes(isSelected()).assertCountEquals(0)
        compose.runOnIdle { known.value = true }
        compose.onNodeWithText(ui(R.string.all_messages)).performClick()
        compose.runOnIdle { assertEquals(listOf("all"), chosen) }
        compose.onNodeWithTag("channel-policy-menu").assertTextContains(ui(R.string.mentions_only))
    }

    @Test
    fun openingAnInboxRowDoesNotAcknowledgeItAndUnavailableRowsCanStillBeMarkedRead() {
        val openable = mutableStateOf(true)
        val read = mutableStateOf<Boolean?>(false)
        var opens = 0
        var reads = 0
        compose.setContent {
            MaterialTheme {
                SdkInboxRowContent(
                    "row",
                    "Community",
                    "Member",
                    "#General",
                    "Preview",
                    null,
                    read.value,
                    false,
                    openable.value,
                    {},
                    { reads++ },
                    { opens++ },
                )
            }
        }
        compose.onNodeWithTag("notification-row").performClick()
        compose.runOnIdle {
            assertEquals(1, opens)
            assertEquals(0, reads)
            openable.value = false
        }
        compose.onNodeWithText(ui(R.string.conversation_unavailable)).assertExists()
        compose.onNodeWithContentDescription(ui(R.string.mark_notification_as_read)).performClick()
        compose.runOnIdle {
            assertEquals(1, opens)
            assertEquals(1, reads)
            read.value = null
        }
        compose
            .onNodeWithTag("notification-row")
            .assert(
                SemanticsMatcher.expectValue(
                    SemanticsProperties.StateDescription,
                    ui(R.string.sdk_notification_read_unknown),
                )
            )
        compose.runOnIdle { read.value = true }
        compose
            .onNodeWithContentDescription(ui(R.string.mark_notification_as_read))
            .assertDoesNotExist()
    }
}
