package io.github.chriexpe.papo.compose

import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import com.papo.sdk.generated.*
import org.junit.Assert.*
import org.junit.Test

class ComposerPresentationTest {
    @Test
    fun transientImeCaretInsideAnEmojiKeepsTheEditorValueWithoutCrossingFfi() {
        val value = TextFieldValue("🙂 caption", TextRange(1), TextRange(0, 2))
        val draft = ComposerDraft(value)
        val analysis = draft.sdkAnalysis()
        assertEquals(value, draft.value)
        assertTrue(analysis.preview.isEmpty())
        assertNull(analysis.mention)
        assertNull(analysis.emoji)
    }

    @Test
    fun sharedMentionReplacementKeepsUnicodeOffsetsAndTheSelectedPerson() {
        val person =
            FfiMentionSuggestion(
                FfiMentionTarget.User("00000000-0000-0000-0000-000000000001"),
                "Ana",
                "ana",
            )
        val draft = ComposerDraft(TextFieldValue("🙂 @an next", TextRange(6)))
        val picked = draft.insertSdk(FfiComposerQuery(FfiTextRange(3uL, 6uL), "an"), "@Ana", person)
        assertEquals("🙂 @Ana next", picked.text)
        assertEquals(8, picked.value.selection.start)
        val later =
            picked
                .copy(value = picked.value.copy(selection = TextRange(0)))
                .edited(TextFieldValue("Hi " + picked.text, TextRange(3)))
        assertEquals(person.target, FfiMentionTarget.User(later.mentions.single().userId))
        assertEquals(6, later.mentions.single().start)
        assertTrue(later.mentions.single().valid(later.text))
    }

    @Test
    fun unavailableAttachmentsAndFailedDependenciesDoNotOfferAnUnusableRetry() {
        val message =
            FfiOperationKind.Message(
                FfiOutgoingMessage("caption", null, emptyList(), emptyList(), null, emptyList())
            )
        val operation =
            FfiOperation(
                "00000000-0000-0000-0000-000000000002",
                "00000000-0000-0000-0000-000000000003",
                message,
                FfiOperationState.FAILED,
                1u,
                null,
                null,
                null,
                false,
                null,
                1,
            )
        assertTrue(outgoingCanRetry(operation))
        listOf(
                FfiOperationFailure.AttachmentLost,
                FfiOperationFailure.AttachmentRefused,
                FfiOperationFailure.Dependency,
            )
            .forEach {
                assertFalse(outgoingCanRetry(operation.copy(failure = it)))
            }
        assertFalse(
            outgoingCanRetry(
                operation.copy(
                    kind =
                        FfiOperationKind.Reaction(
                            FfiMessageTarget.Remote("00000000-0000-0000-0000-000000000004"),
                            null,
                            "🙂",
                            true,
                        )
                )
            )
        )
        assertFalse(outgoingCanRetry(operation.copy(state = FfiOperationState.SENDING)))
    }
}
