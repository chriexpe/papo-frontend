package io.github.chriexpe.papo.compose

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.TextFieldValue
import com.papo.sdk.generated.*
import org.junit.Assert.*
import org.junit.Test

class ComposerSuggestionsTest {
    private val ana = "11111111-1111-4111-8111-111111111111"

    @Test
    fun admittedEveryoneAndPersonSuggestionsKeepDistinctNativeBindings() {
        val draft = ComposerDraft(TextFieldValue("@Ev", TextRange(3)))
        val query = requireNotNull(draft.sdkAnalysis().mention)
        val everyone = FfiMentionSuggestion(FfiMentionTarget.Everyone, "everyone", null)
        val picked = draft.insertSdk(query, "@everyone", everyone)
        assertEquals("@everyone ", picked.text)
        assertEquals(TextRange(10), picked.value.selection)
        assertTrue(picked.mentions.isEmpty())
        assertEquals("@everyone ", encodeComposerMentions(picked.text, picked.sdkMentions()))
        val person = FfiMentionSuggestion(FfiMentionTarget.User(ana), "everyone", "everyone")
        val bound = draft.insertSdk(query, "@everyone", person)
        assertEquals("@mention(<@$ana>) ", encodeComposerMentions(bound.text, bound.sdkMentions()))
    }

    @Test
    fun sharedUnicodeCatalogMatchesPortugueseAccentsAndCompleteGlyphs() {
        val accented =
            searchUnicodeEmoji("coração", 400u).filterIsInstance<FfiEmojiSuggestion.Unicode>()
        val folded =
            searchUnicodeEmoji("coracao", 400u).filterIsInstance<FfiEmojiSuggestion.Unicode>()
        assertTrue(accented.any { it.emoji.glyph == "❤️" })
        assertEquals(accented.map { it.emoji.glyph }, folded.map { it.emoji.glyph })
        assertEquals("👍", requireNotNull(unicodeEmoji("👍")).glyph)
        assertTrue(searchUnicodeEmoji("zzzznomatch", 12u).isEmpty())
    }

    @Test
    fun unicodeReplacementRespectsSharedRangeAndKeepsAdjacentMentionIdentityAndCaret() {
        val text = "🙂 :thumbs_up: \t@Ana"
        val draft =
            ComposerDraft(
                TextFieldValue(text, TextRange(text.indexOf('_')), TextRange(3, text.indexOf('_'))),
                listOf(ComposerMention(text.indexOf("@Ana"), "Ana", ana)),
            )
        val picked = draft.insertSdk(requireNotNull(draft.sdkAnalysis().emoji), "👍")
        assertEquals("🙂 👍 _up: \t@Ana", picked.text)
        assertEquals(TextRange(6), picked.value.selection)
        assertNull(picked.value.composition)
        assertEquals(ana, picked.mentions.single().userId)
        assertEquals(
            "🙂 👍 _up: \t@mention(<@$ana>)",
            encodeComposerMentions(picked.text, picked.sdkMentions()),
        )
        assertEquals(picked.mentions, ComposerDraft.restore(picked.text, picked.json()).mentions)
        val composing = picked.edited(picked.value.copy(composition = TextRange(0, 2)))
        assertEquals(picked.text, composing.text)
        assertEquals(picked.mentions, composing.mentions)
        assertNull(ComposerDraft(TextFieldValue(":thumbs up", TextRange(10))).sdkAnalysis().emoji)
    }

    @Test
    fun everyoneHighlightUsesProjectedOffsetsAndDoesNotCreateMentionBindings() {
        val draft = ComposerDraft(TextFieldValue(":papo_wave: @everyone"))
        val analysis = draft.sdkAnalysis()
        val preview = analysis.nativePreview(highlightEveryone = true)
        val stickers = composerStickers(draft.text, mapOf("papo_wave" to "wave"), preview)
        val highlighted =
            ComposerProjection(draft, stickers, setOf("wave"), Color.Blue, true, preview)
        assertEquals("\u3000 @everyone", highlighted.annotated.text)
        assertTrue(
            highlighted.annotated.spanStyles.any {
                it.start == 2 && it.end == 11 && it.item.fontWeight == FontWeight.Bold
            }
        )
        assertFalse(
            ComposerProjection(
                    draft,
                    stickers,
                    setOf("wave"),
                    Color.Blue,
                    false,
                    analysis.nativePreview(),
                )
                .annotated
                .spanStyles
                .any { it.item.fontWeight == FontWeight.Bold }
        )
        assertTrue(draft.mentions.isEmpty())
        val literal = ComposerDraft(TextFieldValue("`@everyone`"))
        assertFalse(
            ComposerProjection(
                    literal,
                    emptyList(),
                    emptySet(),
                    Color.Blue,
                    true,
                    literal.sdkAnalysis().nativePreview(true),
                )
                .annotated
                .spanStyles
                .any { it.item.fontWeight == FontWeight.Bold }
        )
    }
}
