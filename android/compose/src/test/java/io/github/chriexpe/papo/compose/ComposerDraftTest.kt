package io.github.chriexpe.papo.compose

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.TextFieldValue
import com.papo.sdk.generated.FfiCustomEmoji
import com.papo.sdk.generated.FfiMediaSource
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ComposerDraftTest {
    private val ana = "0b6f5f8e-2a3c-4d1e-9f00-1234567890ab"

    @Test
    fun editingRepeatedNamesDeletesTheSelectedBindingRatherThanTheFirstMatchingLabel() {
        val twoNames =
            ComposerDraft(
                TextFieldValue("@Sam @Sam", TextRange(0, 5)),
                listOf(
                    ComposerMention(0, "Sam", "first", allowAdjacent = true),
                    ComposerMention(5, "Sam", "second", allowAdjacent = true),
                ),
            )
        val removed = twoNames.edited(TextFieldValue("@Sam", TextRange(0)))
        assertEquals("second", removed.mentions.single().userId)
        assertEquals(0, removed.mentions.single().binding(removed.text).range.start.toInt())
    }

    @Test
    fun heldAuthorMentionAddsBoundaryAndPreservesAccountIdentity() {
        val draft =
            ComposerDraft(TextFieldValue("hello", TextRange(5)))
                .mention(ana, "Ana")
                .mention(ana, "Ana")
        assertEquals("hello @Ana @Ana ", draft.text)
        assertEquals(listOf(ana, ana), draft.mentions.map { it.userId })
        assertTrue(draft.mentions.all { it.valid(draft.text) })
        assertEquals(
            listOf(6, 11),
            draft.mentions.map { it.binding(draft.text).range.start.toInt() },
        )
    }

    @Test
    fun suggestionsReplaceTheTokenAtCursorAndLeaveOneSpace() {
        val initial = ComposerDraft(TextFieldValue("hi @An   there", TextRange(6)))
        val picked = initial.insert("@Ana", initial.trigger(), ana, "Ana")
        assertEquals("hi @Ana there", picked.text)
        assertEquals(TextRange(8), picked.value.selection)
        assertEquals(ana, picked.mentions.single().userId)
        assertNull(ComposerDraft(TextFieldValue("mail@An", TextRange(7))).trigger())
        assertNull(ComposerDraft(TextFieldValue("https:", TextRange(6))).trigger())
        assertNull(picked.trigger())
    }

    @Test
    fun mentionIdentitySurvivesEditsAndEmojiUtf16Offsets() {
        val initial = ComposerDraft(TextFieldValue("🙂 @An", TextRange(6)))
        val picked = initial.insert("@Ana", initial.trigger(), ana, "Ana")
        assertEquals(3, picked.mentions.single().start)
        val binding = picked.mentions.single().binding(picked.text)
        // The SDK reads mention ranges in UTF-16 units, as the editor counts them.
        assertEquals(3, binding.range.start.toInt())
        assertEquals(7, binding.range.end.toInt())
        val shifted = picked.edited(TextFieldValue("hello " + picked.text, TextRange(0)))
        assertEquals(9, shifted.mentions.single().start)
        val altered = picked.edited(TextFieldValue("🙂 @Anna "))
        assertTrue(altered.mentions.isEmpty())
    }

    @Test
    fun inlineStickerMappingAndBackspaceKeepEditingAtomic() {
        val wave =
            FfiCustomEmoji(
                "demo-wave",
                "papo_wave",
                "png",
                "2026-01-01T00:00:00Z",
                FfiMediaSource.Emoji("demo-wave", "1"),
            )
        val text = ":papo_wave: @Ana "
        val draft =
            ComposerDraft(
                TextFieldValue(text, TextRange(11)),
                listOf(ComposerMention(12, "Ana", ana)),
            )
        val stickers = composerStickers(text, listOf(wave))
        val projection = ComposerProjection(draft, stickers, setOf("demo-wave"), Color.Blue)
        assertEquals("　 @Ana ", projection.annotated.text)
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

    @Test
    fun pickedEveryoneAndStickersBecomeTheirTokens() {
        val everyone = ComposerDraft(TextFieldValue("hi @ev", TextRange(6)))
        val withEveryone =
            everyone.pickSuggestion(ComposerSuggestion.Everyone, everyone.trigger()!!)
        assertEquals("hi @everyone ", withEveryone.text)
        assertTrue(withEveryone.mentions.isEmpty())

        val sticker = ComposerDraft(TextFieldValue("look :wav", TextRange(9)))
        val wave =
            com.papo.sdk.generated.FfiCustomEmoji(
                "w1",
                "wave",
                "png",
                "",
                com.papo.sdk.generated.FfiMediaSource.Blob("w1"),
            )
        val trigger = sticker.trigger()!!
        assertFalse(trigger.people)
        assertEquals(
            "look :wave: ",
            sticker.pickSuggestion(ComposerSuggestion.Sticker(wave), trigger).text,
        )
    }
}
