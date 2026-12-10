package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.GifBox
import androidx.compose.material.icons.outlined.SentimentSatisfiedAlt
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/**
 * Existing native editor/keyboard scenarios, now consuming shared analysis without a client mirror.
 */
class NativeComposerUiTest {
    @get:Rule val compose = createComposeRule()
    private val draft = mutableStateOf(ComposerDraft())
    private val submitOnEnter = mutableStateOf(false)
    private val sent = mutableListOf<String>()

    @Before
    fun resources() {
        AppLanguage.update(InstrumentationRegistry.getInstrumentation().targetContext)
    }

    private fun content(narrow: Boolean = false) {
        compose.setContent {
            val density = LocalDensity.current
            CompositionLocalProvider(
                LocalDensity provides
                    Density(density.density, if (narrow) 2f else density.fontScale),
                LocalUiDimensions provides
                    UiDimensions(if (narrow) UiDensity.Compact else UiDensity.Normal),
            ) {
                MaterialTheme {
                    val preview = draft.value.sdkAnalysis().nativePreview()
                    Box(if (narrow) Modifier.width(320.dp) else Modifier.fillMaxWidth()) {
                        AdaptiveComposer(
                            draft.value,
                            editor = { modifier, spans ->
                                NativeComposerInput(
                                    draft.value,
                                    this@NativeComposerUiTest,
                                    "Message",
                                    { draft.value = it },
                                    emptyList(),
                                    spans,
                                    false,
                                    { _, _ -> null },
                                    modifier,
                                    onSubmit =
                                        if (submitOnEnter.value) ({ sent.add(draft.value.text) })
                                        else null,
                                )
                            },
                            actions = {
                                IconButton(onClick = {}, modifier = Modifier.size(48.dp)) {
                                    Icon(
                                        Icons.Outlined.SentimentSatisfiedAlt,
                                        ui(R.string.emoji_and_stickers),
                                    )
                                }
                                IconButton(onClick = {}, modifier = Modifier.size(48.dp)) {
                                    Icon(Icons.Outlined.GifBox, ui(R.string.gif_picker))
                                }
                                ComposerSendButton(
                                    draft.value.text.isNotEmpty(),
                                    true,
                                    false,
                                    { sent.add(draft.value.text) },
                                    {},
                                )
                            },
                            markdown = preview,
                        )
                    }
                }
            }
        }
    }

    @Test
    fun multilineComposerUsesFullWidthWithoutLosingFocusAndReturnsToCompactPlacement() {
        content()
        val input = compose.onNodeWithTag("composer-input")
        input.performClick()
        input.performTextInput("x")
        val compactWidth = input.fetchSemanticsNode().boundsInRoot.width
        val text = "A longer draft that should have room across the composer.\nSecond line 🙂"
        input.performTextReplacement(text)
        input.assertIsFocused()
        val expanded = input.fetchSemanticsNode().boundsInRoot
        val actions = compose.onNodeWithTag("composer-actions").fetchSemanticsNode().boundsInRoot
        assertTrue(expanded.width > compactWidth)
        assertTrue(expanded.bottom <= actions.top)
        input.performTextInput(" more")
        input.assertIsFocused().assertTextEquals(text + " more")
        input.performTextReplacement("x")
        input.assertIsFocused()
        assertEquals(compactWidth, input.fetchSemanticsNode().boundsInRoot.width, 1f)
    }

    @Test
    fun compactComposerKeepsActionsReachableAtNarrowWidthAndDoubleSystemTextSize() {
        content(narrow = true)
        val input = compose.onNodeWithTag("composer-input")
        input.performTextInput("A multiline draft with larger text\nand a second line")
        input.assertIsFocused()
        val actions = compose.onNodeWithTag("composer-actions").fetchSemanticsNode().boundsInRoot
        assertTrue(input.fetchSemanticsNode().boundsInRoot.bottom <= actions.top)
        val pixels =
            InstrumentationRegistry.getInstrumentation()
                .targetContext
                .resources
                .displayMetrics
                .density
        listOf(ui(R.string.emoji_and_stickers), ui(R.string.gif_picker), ui(R.string.send_message))
            .forEach { label ->
                val button =
                    compose
                        .onNodeWithContentDescription(label)
                        .assertIsDisplayed()
                        .fetchSemanticsNode()
                        .boundsInRoot
                assertTrue(button.width >= 48 * pixels - 1)
                assertTrue(button.height >= 48 * pixels - 1)
                assertTrue(button.right <= actions.right + 1)
            }
    }

    @Test
    fun composerPreviewsMarkdownWhileKeepingSourceAndSelectionEditable() {
        content()
        val input = compose.onNodeWithTag("composer-input")
        fun layout(): TextLayoutResult {
            val results = mutableListOf<TextLayoutResult>()
            input.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(results) }
            return results.single()
        }
        input.performTextReplacement("# Test")
        assertTrue(layout().layoutInput.text.spanStyles.any { it.item.fontSize.value == 24f })
        input.assert(
            SemanticsMatcher.expectValue(SemanticsProperties.InputText, AnnotatedString("# Test"))
        )
        input.performTextInputSelection(TextRange(2, 6))
        input.performTextInput("Renamed")
        input.assert(
            SemanticsMatcher.expectValue(
                SemanticsProperties.InputText,
                AnnotatedString("# Renamed"),
            )
        )
        assertTrue(layout().layoutInput.text.spanStyles.any { it.item.fontSize.value == 24f })
        input.performTextReplacement("# Preview\nbody")
        assertEquals("A heading newline must not add an empty paragraph", 2, layout().lineCount)
        val source = "# Preview\n**bold** *italic* ~~gone~~\n`val answer = 42`"
        input.performTextReplacement(source)
        val preview = layout().layoutInput.text
        assertEquals(source, preview.text)
        assertTrue(
            preview.spanStyles.any {
                it.item.fontWeight == androidx.compose.ui.text.font.FontWeight.Bold
            }
        )
        assertTrue(
            preview.spanStyles.any {
                it.item.fontStyle == androidx.compose.ui.text.font.FontStyle.Italic
            }
        )
        assertTrue(
            preview.spanStyles.any {
                it.item.textDecoration == androidx.compose.ui.text.style.TextDecoration.LineThrough
            }
        )
        assertTrue(
            preview.spanStyles.any {
                it.item.fontFamily == androidx.compose.ui.text.font.FontFamily.Monospace
            }
        )
    }

    @Test
    fun enterToSendDefaultsOffPreservesMultilineInputAndUsesBothKeyboardSendPaths() {
        content()
        val input = compose.onNodeWithTag("composer-input")
        input.performClick()
        input.performTextInput("First")
        input.performKeyInput { pressKey(Key.Enter) }
        compose.runOnIdle { assertTrue(sent.isEmpty()) }
        input.assertTextEquals("First\n")
        input.performTextReplacement("First\nSecond")
        compose.runOnIdle { submitOnEnter.value = true }
        input.performImeAction()
        compose.runOnIdle { assertEquals(listOf("First\nSecond"), sent) }
        input.performKeyInput {
            keyDown(Key.Enter)
            keyUp(Key.Enter)
        }
        compose.runOnIdle { assertEquals(listOf("First\nSecond", "First\nSecond"), sent) }
        compose.runOnIdle {
            draft.value =
                draft.value.copy(value = draft.value.value.copy(composition = TextRange(0, 5)))
        }
        input.performKeyInput {
            keyDown(Key.Enter)
            keyUp(Key.Enter)
        }
        compose.runOnIdle { assertEquals("IME confirmation must not submit", 2, sent.size) }
    }
}
