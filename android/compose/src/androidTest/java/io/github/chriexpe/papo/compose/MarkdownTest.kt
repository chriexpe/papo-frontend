package io.github.chriexpe.papo.compose

import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import com.papo.sdk.generated.*
import org.junit.Assert.*
import org.junit.Test

class MarkdownTest {
    @Test
    fun sharedParserPublishesStructuredBlocksAndSafeLinks() {
        parseMessageContent(
                "# Heading\n\n**bold** *italic* ~~gone~~ `:literal:`\n\n> quote\n\n3. first\n4. second\n\n- [x] done\n- [ ] todo\n\n```kotlin\nval x = 1\n```\n\n| A | B |\n| :-- | --: |\n| one | two |\n\n[safe](https://chat.test/path) [unsafe](javascript:alert(1))\n\n---"
            )
            .use { content ->
                val blocks = content.blocks()
                assertTrue(blocks.any { it is FfiBlock.Heading })
                assertTrue(blocks.any { it is FfiBlock.Quote })
                assertTrue(blocks.any { it is FfiBlock.ListBlock })
                assertTrue(blocks.any { it == FfiBlock.Rule })
                assertEquals("kotlin", blocks.filterIsInstance<FfiBlock.Code>().single().info)
                val runs = blocks.filterIsInstance<FfiBlock.Paragraph>().flatMap { it.inlines }
                val text = runs.filterIsInstance<FfiInline.Text>()
                assertTrue(text.any { it.text == "bold" && it.style.bold })
                assertTrue(text.any { it.text == "italic" && it.style.italic })
                assertTrue(text.any { it.text == "gone" && it.style.strikethrough })
                assertTrue(runs.any { it is FfiInline.Code && it.text == ":literal:" })
                assertTrue(text.any { it.link == "https://chat.test/path" })
                assertFalse(text.any { it.link?.startsWith("javascript:") == true })
                assertEquals(
                    listOf(FfiTableAlignment.LEFT, FfiTableAlignment.RIGHT),
                    blocks.filterIsInstance<FfiBlock.Table>().single().alignments,
                )
                assertEquals(
                    listOf(true, false),
                    blocks
                        .filterIsInstance<FfiBlock.ListBlock>()
                        .flatMap { it.items }
                        .mapNotNull { it.task },
                )
            }
    }

    @Test
    fun codeAndNamedLinksRemainLiteralParsedContent() {
        parseMessageContent(
                "`https://cdn.test/literal.mp4` [label](https://cdn.test/named.png)\n\n```\nhttps://cdn.test/fenced.mp4\n```"
            )
            .use { content ->
                val blocks = content.blocks()
                val runs = blocks.filterIsInstance<FfiBlock.Paragraph>().flatMap { it.inlines }
                assertTrue(
                    runs.any { it is FfiInline.Code && it.text == "https://cdn.test/literal.mp4" }
                )
                assertTrue(
                    runs.any {
                        it is FfiInline.Text &&
                            it.text == "label" &&
                            it.link == "https://cdn.test/named.png"
                    }
                )
                assertEquals(
                    "https://cdn.test/fenced.mp4\n",
                    blocks.filterIsInstance<FfiBlock.Code>().single().text,
                )
            }
    }

    @Test
    fun formattingPairsMarkersAndPreservesUnicodeAndMentionIdentity() {
        val formatter = ComposerFormatting()
        try {
            val id = "11111111-1111-4111-8111-111111111111"
            val person = FfiMentionSuggestion(FfiMentionTarget.User(id), "Ana", "ana")
            var draft = ComposerDraft().insertSdk(null, "@Ana", person)
            fun type(text: String) {
                text.codePoints().toArray().forEach { c ->
                    val token = String(Character.toChars(c))
                    val at = draft.value.selection.end
                    val next = draft.text.replaceRange(at, at, token)
                    draft =
                        formatter.edit(
                            draft,
                            TextFieldValue(next, TextRange(at + token.length)),
                            emptyList(),
                        )
                }
            }
            type("🙂 **hello")
            assertEquals("@Ana 🙂 **hello**", draft.text)
            assertEquals(id, draft.mentions.single().userId)
            draft = requireNotNull(formatter.skip(draft))
            assertEquals("@Ana 🙂 **hello** ", draft.text)
            assertEquals(draft.text.length, draft.value.selection.end)
            type("~~gone~~")
            assertEquals("@Ana 🙂 **hello** ~~gone~~ ", draft.text)
            assertEquals(
                "@mention(<@$id>) 🙂 **hello** ~~gone~~ ",
                encodeComposerMentions(draft.text, draft.sdkMentions()),
            )
        } finally {
            formatter.close()
        }
    }

    @Test
    fun imeCompositionMovesAnExistingCloserWithoutRewritingTheComposingWord() {
        val formatter = ComposerFormatting()
        try {
            var draft = ComposerDraft(TextFieldValue("*", TextRange(1)))
            draft = formatter.edit(draft, TextFieldValue("**", TextRange(2)), emptyList())
            val composing = TextFieldValue("**cafe**", TextRange(6), TextRange(2, 6))
            draft = formatter.edit(draft, composing, emptyList())
            assertEquals(composing, draft.value)
            val corrected = TextFieldValue("**café**", TextRange(6), TextRange(2, 6))
            draft = formatter.edit(draft, corrected, emptyList())
            assertEquals(corrected, draft.value)
            draft = formatter.edit(draft, corrected.copy(composition = null), emptyList())
            draft = formatter.edit(draft, TextFieldValue("**café***", TextRange(7)), emptyList())
            draft = formatter.edit(draft, TextFieldValue("**café***", TextRange(8)), emptyList())
            assertEquals("**café** ", draft.text)
        } finally {
            formatter.close()
        }
    }

    @Test
    fun compositionSelectionPasteAndProgrammaticChangesDoNotRewriteText() {
        val formatter = ComposerFormatting()
        try {
            val empty = ComposerDraft()
            val incomplete = TextFieldValue("\uD83D", TextRange(1))
            assertEquals(incomplete, formatter.edit(empty, incomplete, emptyList()).value)
            val composing = TextFieldValue("**", TextRange(2), TextRange(0, 2))
            assertEquals(composing, formatter.edit(empty, composing, emptyList()).value)
            val committed = ComposerDraft(composing)
            assertEquals(
                "**",
                formatter.edit(committed, TextFieldValue("**", TextRange(2)), emptyList()).text,
            )
            assertEquals(
                "**pasted",
                formatter.edit(empty, TextFieldValue("**pasted", TextRange(8)), emptyList()).text,
            )
            val selected = ComposerDraft(TextFieldValue("replace", TextRange(0, 7)))
            assertEquals(
                "`",
                formatter.edit(selected, TextFieldValue("`", TextRange(1)), emptyList()).text,
            )
            var draft = ComposerDraft(TextFieldValue("*", TextRange(1)))
            draft = formatter.edit(draft, TextFieldValue("**", TextRange(2)), emptyList())
            assertEquals("****", draft.text)
            val reset = ComposerDraft(TextFieldValue("unrelated **tail**", TextRange(10)))
            assertNull(formatter.skip(reset))
        } finally {
            formatter.close()
        }
    }
}
