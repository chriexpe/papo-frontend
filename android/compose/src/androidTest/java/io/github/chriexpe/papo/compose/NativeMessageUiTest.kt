package io.github.chriexpe.papo.compose

import android.content.ClipboardManager
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.test.platform.app.InstrumentationRegistry
import com.papo.sdk.generated.*
import java.time.LocalDate
import org.junit.Assert.*
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/**
 * Native layout over explicit shared content records; no authenticated sample or legacy reducer.
 */
class NativeMessageUiTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun resources() {
        AppLanguage.update(InstrumentationRegistry.getInstrumentation().targetContext)
    }

    @Test
    fun markdownRendersRichBlocksAndCopiesCode() {
        val blocks =
            parseMessageContent(
                    "# Rich message\n\n**Bold** and *italic*.\n\n> A quoted thought\n\n- [x] Completed task\n- [ ] Next task\n\n```kotlin\nval answer = 42\n```\n\n| Name | State |\n| :-- | --: |\n| Papo | Ready |"
                )
                .use { it.blocks() }
        compose.setContent {
            MaterialTheme {
                Column(Modifier.verticalScroll(rememberScrollState()).padding(16.dp)) {
                    MessageBlocks(blocks, null, emptyList())
                }
            }
        }
        compose.onNodeWithText("Rich message").assertIsDisplayed()
        compose.onNodeWithText("A quoted thought").assertIsDisplayed()
        compose.onNodeWithText("Completed task").assertIsDisplayed()
        compose.onNodeWithText("val answer = 42").performScrollTo().assertIsDisplayed()
        compose.onNodeWithContentDescription(ui(R.string.copy_code)).performClick()
        compose.waitForIdle()
        val clipboard =
            InstrumentationRegistry.getInstrumentation()
                .targetContext
                .getSystemService(ClipboardManager::class.java)
        assertEquals("val answer = 42\n", clipboard.primaryClip?.getItemAt(0)?.text?.toString())
        compose.onNodeWithText("Ready").performScrollTo().assertIsDisplayed()
    }

    @Test
    fun extraCompactBadgePaddingAuthorGapsAndStackedVariantSurviveLargeText() {
        val stacked = mutableStateOf(false)
        compose.setContent {
            val base = LocalDensity.current
            CompositionLocalProvider(
                LocalMessageAppearance provides
                    MessageAppearance(
                        AccountFontSize.Large,
                        MessageDensity.ExtraCompact,
                        stacked = stacked.value,
                    ),
                LocalDensity provides Density(base.density, 1.6f),
            ) {
                MaterialTheme(typography = messageTypography(AccountFontSize.Large)) {
                    Column(Modifier.width(360.dp).padding(8.dp)) {
                        listOf("Bom dia", "Bom dia Sony", "Bom dia amigos").forEachIndexed {
                            index,
                            body ->
                            val author = if (index < 2) "Bread" else "Sone"
                            val inlines =
                                remember(body) {
                                    parseMessageContent(body).use {
                                        it.blocks()
                                            .filterIsInstance<FfiBlock.Paragraph>()
                                            .single()
                                            .inlines
                                    }
                                }
                            SdkMessageFrame(
                                owner = null,
                                id = "compact-$index",
                                author = author,
                                avatar = null,
                                authorColor = Color.Blue,
                                external = true,
                                time = "12:00",
                                grouped = index == 1,
                                onActions = {},
                                showCompactTime = index != 1,
                                content = { prefix ->
                                    MessageInlines(inlines, null, emptyList(), prefix = prefix)
                                },
                                avatarContent = { Avatar(author, it) },
                            )
                        }
                    }
                }
            }
        }
        fun assertBadgesFit() {
            val badges = compose.onAllNodesWithText("APP", useUnmergedTree = true)
            badges.assertCountEquals(2)
            repeat(2) { index ->
                val layouts = mutableListOf<TextLayoutResult>()
                badges[index].performSemanticsAction(SemanticsActions.GetTextLayoutResult) {
                    it(layouts)
                }
                val result = layouts.single()
                assertFalse("APP reserves its full text height", result.didOverflowHeight)
                assertTrue(result.getLineRight(0) <= result.size.width + 1f)
                assertEquals(1, result.lineCount)
            }
        }
        assertBadgesFit()
        val inline = compose.onAllNodesWithText("Bom dia", substring = true, useUnmergedTree = true)
        val sameAuthorGap =
            inline[1].fetchSemanticsNode().boundsInRoot.top -
                inline[0].fetchSemanticsNode().boundsInRoot.bottom
        val newAuthorGap =
            inline[2].fetchSemanticsNode().boundsInRoot.top -
                inline[1].fetchSemanticsNode().boundsInRoot.bottom
        assertTrue(
            "Author changes retain more space than continuations",
            newAuthorGap > sameAuthorGap + 4f,
        )
        compose.runOnIdle { stacked.value = true }
        assertBadgesFit()
        val author =
            compose
                .onAllNodesWithText("Bread", substring = true, useUnmergedTree = true)[0]
                .fetchSemanticsNode()
                .boundsInRoot
        val body =
            compose
                .onNodeWithText("Bom dia", useUnmergedTree = true)
                .fetchSemanticsNode()
                .boundsInRoot
        assertTrue("Stacked messages start below the author", body.top >= author.bottom)
    }

    @Test
    fun authorProfileAndHeldMentionRemainSeparateNativeGestures() {
        val actions = mutableListOf<String>()
        compose.setContent {
            MaterialTheme {
                SdkMessageFrame(
                    owner = null,
                    id = "author",
                    author = "Ana",
                    avatar = null,
                    authorColor = Color.Blue,
                    external = false,
                    time = "12:00",
                    onActions = {},
                    onAuthor = { actions.add("profile") },
                    onMention = { actions.add("mention") },
                    content = { Text("Message body") },
                    avatarContent = { Avatar("Ana", it) },
                )
            }
        }
        compose.onNodeWithTag("author-author").performClick()
        compose.onNodeWithTag("author-author").performTouchInput { longClick() }
        compose.runOnIdle { assertEquals(listOf("profile", "mention"), actions) }
        val layouts = mutableListOf<TextLayoutResult>()
        compose.onNodeWithTag("author-author").performSemanticsAction(
            SemanticsActions.GetTextLayoutResult
        ) {
            it(layouts)
        }
        assertEquals(Color.Blue, layouts.single().layoutInput.style.color)
    }

    @Test
    fun disablingGroupingRestoresEachNativeHeadingAndAvatar() {
        val grouped = mutableStateOf(true)
        compose.setContent {
            CompositionLocalProvider(
                LocalMessageAppearance provides MessageAppearance(grouped = grouped.value)
            ) {
                MaterialTheme {
                    Column {
                        repeat(2) { index ->
                            SdkMessageFrame(
                                owner = null,
                                id = "group-$index",
                                author = "Ana",
                                avatar = null,
                                authorColor = Color.Blue,
                                external = false,
                                time = "12:00",
                                grouped = index == 1,
                                onActions = {},
                                content = { Text("Message $index") },
                                avatarContent = { Avatar("Ana", it.testTag("avatar-$index")) },
                            )
                        }
                    }
                }
            }
        }
        compose.onNodeWithTag("author-group-0").assertExists()
        compose.onNodeWithTag("avatar-0").assertExists()
        compose.onNodeWithTag("author-group-1").assertDoesNotExist()
        compose.onNodeWithTag("avatar-1").assertDoesNotExist()
        compose.runOnIdle { grouped.value = false }
        compose.onNodeWithTag("author-group-1").assertExists()
        compose.onNodeWithTag("avatar-1").assertExists()
    }

    @Test
    fun conversationDateHeaderHasItsOwnNativeRow() {
        val date = LocalDate.of(2026, 10, 24)
        compose.setContent {
            MaterialTheme {
                Column {
                    ConversationDateHeader(date)
                    Text("Message", Modifier.testTag("message"))
                }
            }
        }
        val header =
            compose.onNodeWithTag("conversation-date-$date").fetchSemanticsNode().boundsInRoot
        val message = compose.onNodeWithTag("message").fetchSemanticsNode().boundsInRoot
        assertTrue(header.height > 0)
        assertTrue(header.bottom <= message.top)
    }
}
