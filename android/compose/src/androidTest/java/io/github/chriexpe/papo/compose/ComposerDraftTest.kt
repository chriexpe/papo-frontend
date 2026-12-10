package io.github.chriexpe.papo.compose

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.TextFieldValue
import com.papo.sdk.generated.*
import org.junit.Assert.*
import org.junit.Test

class ComposerDraftTest {
    private val ana = "11111111-1111-4111-8111-111111111111"
    private val other = "22222222-2222-4222-8222-222222222222"
    private val suggestion
        get() = FfiMentionSuggestion(FfiMentionTarget.User(ana), "Ana", "ana")

    @Test
    fun editingRepeatedNamesDeletesTheSelectedBindingRatherThanTheFirstMatchingLabel() {
        val decoded =
            FfiDecodedMentions(
                "🙂 @Ana @Ana @missing",
                listOf(
                    FfiComposerMention(ana, FfiTextRange(3u, 7u), "@Ana"),
                    FfiComposerMention(ana, FfiTextRange(8u, 12u), "@Ana"),
                    FfiComposerMention(other, FfiTextRange(13u, 21u), "@missing"),
                ),
            )
        val draft = decoded.nativeDraft()
        val twoNames =
            ComposerDraft(
                TextFieldValue("@Sam @Sam", TextRange(0, 5)),
                listOf(
                    ComposerMention(0, "Sam", ana, allowAdjacent = true),
                    ComposerMention(5, "Sam", other, allowAdjacent = true),
                ),
            )
        val removed = twoNames.edited(TextFieldValue("@Sam", TextRange(0)))
        assertEquals(other, removed.mentions.single().userId)
        assertEquals(
            "@mention(<@$other>)",
            encodeComposerMentions(removed.text, removed.sdkMentions()),
        )
        val decorated =
            draft
                .copy(value = draft.value.copy(selection = TextRange(0)))
                .edited(TextFieldValue("**" + draft.text, TextRange(2)))
        val wrapped =
            decorated
                .copy(value = decorated.value.copy(selection = TextRange(decorated.text.length)))
                .edited(TextFieldValue(decorated.text + "**", TextRange(decorated.text.length + 2)))
        assertEquals(3, wrapped.mentions.size)
        val restored = ComposerDraft.restore(wrapped.text, wrapped.json())
        assertEquals(wrapped.mentions, restored.mentions)
        assertEquals(
            "**🙂 @mention(<@$ana>) @mention(<@$ana>) @mention(<@$other>)**",
            encodeComposerMentions(restored.text, restored.sdkMentions()),
        )
    }

    @Test
    fun heldAuthorMentionAddsBoundaryAndPreservesAccountIdentity() {
        val initial = ComposerDraft(TextFieldValue("hello", TextRange(5)))
        val draft = initial.insertSdk(null, "@Ana", suggestion).insertSdk(null, "@Ana", suggestion)
        assertEquals("hello @Ana @Ana ", draft.text)
        assertEquals(listOf(ana, ana), draft.mentions.map { it.userId })
        assertTrue(draft.mentions.all { it.valid(draft.text) })
        assertEquals(
            "hello @mention(<@$ana>) @mention(<@$ana>) ",
            encodeComposerMentions(draft.text, draft.sdkMentions()),
        )
    }

    @Test
    fun suggestionsReplaceTheTokenAtCursorAndLeaveOneSpace() {
        val initial = ComposerDraft(TextFieldValue("hi @An   there", TextRange(6)))
        val picked = initial.insertSdk(initial.sdkAnalysis().mention, "@Ana", suggestion)
        assertEquals("hi @Ana there", picked.text)
        assertEquals(TextRange(8), picked.value.selection)
        assertEquals(ana, picked.mentions.single().userId)
        assertNull(ComposerDraft(TextFieldValue("mail@An", TextRange(7))).sdkAnalysis().mention)
        assertNull(ComposerDraft(TextFieldValue("https:", TextRange(6))).sdkAnalysis().emoji)
        assertNull(picked.sdkAnalysis().mention)
        val restored = ComposerDraft.restore(picked.text, picked.json())
        assertEquals(picked.mentions, restored.mentions)
    }

    @Test
    fun mentionIdentitySurvivesEditsAndEmojiUtf16Offsets() {
        val initial = ComposerDraft(TextFieldValue("🙂 @An", TextRange(6)))
        val picked = initial.insertSdk(initial.sdkAnalysis().mention, "@Ana", suggestion)
        assertEquals(3, picked.mentions.single().start)
        assertEquals(
            "🙂 @mention(<@$ana>) ",
            encodeComposerMentions(picked.text, picked.sdkMentions()),
        )
        val shifted = picked.edited(TextFieldValue("hello " + picked.text, TextRange(0)))
        assertEquals(9, shifted.mentions.single().start)
        assertEquals(
            "hello 🙂 @mention(<@$ana>) ",
            encodeComposerMentions(shifted.text, shifted.sdkMentions()),
        )
        val altered = picked.edited(TextFieldValue("🙂 @Anna "))
        assertTrue(altered.mentions.isEmpty())
    }

    @Test
    fun inlineStickerMappingAndBackspaceKeepEditingAtomic() {
        val text = ":papo_wave: @Ana "
        val draft =
            ComposerDraft(
                TextFieldValue(text, TextRange(11)),
                listOf(ComposerMention(12, "Ana", ana)),
            )
        val preview = draft.sdkAnalysis().nativePreview()
        val stickers = composerStickers(text, mapOf("papo_wave" to "wave"), preview)
        val projection =
            ComposerProjection(draft, stickers, setOf("wave"), Color.Blue, markdown = preview)
        assertEquals("\u3000 @Ana ", projection.annotated.text)
        assertEquals(1, projection.positions.size)
        val offsets = (0..text.length).map { projection.mapping.originalToTransformed(it) }
        assertEquals(offsets.sorted(), offsets)
        assertEquals(11, projection.mapping.transformedToOriginal(1))
        assertTrue(
            projection.annotated.spanStyles.any {
                it.item.fontWeight == FontWeight.Bold && it.start == 2
            }
        )
        val deleted =
            draft.deleteSticker(
                TextFieldValue(text.removeRange(10, 11), TextRange(10)),
                stickers.map { it.range },
            )
        assertEquals(" @Ana ", deleted.text)
        assertEquals(TextRange(0), deleted.value.selection)
        assertEquals(1, deleted.mentions.single().start)
    }
}
