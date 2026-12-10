package io.github.chriexpe.papo.compose

import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import com.papo.sdk.generated.FfiPairClosing
import com.papo.sdk.generated.FfiPairEdit
import com.papo.sdk.generated.FfiTextChangeSource

/**
 * Only actual collapsed keyboard edits reach the shared formatter. IME composition, selected
 * replacements, paste and programmatic mention/sticker inserts keep native text semantics. Apply
 * the user's edit first to retain bound mention identities.
 */
internal class ComposerFormatting : AutoCloseable {
    private val assistant = FfiPairClosing()
    private var expected: String? = null

    fun sync(draft: ComposerDraft) {
        if (expected != draft.text) {
            assistant.reset()
            expected = draft.text
        }
    }

    fun edit(draft: ComposerDraft, next: TextFieldValue, stickers: List<IntRange>): ComposerDraft {
        sync(draft)
        val written = draft.deleteSticker(next, stickers)
        val nativeEdit =
            draft.value.selection.collapsed &&
                next.selection.collapsed &&
                written.value == next &&
                draft.text.validUnicode() &&
                next.text.validUnicode() &&
                next.text.validUtf16Boundary(next.selection.end)
        val edit =
            when {
                !nativeEdit -> {
                    assistant.reset()
                    null
                }
                draft.value.composition != null || next.composition != null -> {
                    assistant.change(
                        draft.text,
                        next.text,
                        next.selection.end.toULong(),
                        FfiTextChangeSource.IME_COMMIT,
                    )
                    null
                }
                else ->
                    assistant.change(
                        draft.text,
                        next.text,
                        next.selection.end.toULong(),
                        if (next.text.length - draft.text.length > 2) FfiTextChangeSource.PASTE
                        else FfiTextChangeSource.TYPING,
                    )
            }
        val result = edit?.let { written.applyFormatting(it) } ?: written
        expected = result.text
        return result
    }

    fun skip(draft: ComposerDraft): ComposerDraft? {
        sync(draft)
        if (
            draft.value.composition != null ||
                !draft.value.selection.collapsed ||
                !draft.text.validUnicode() ||
                !draft.text.validUtf16Boundary(draft.value.selection.end)
        )
            return null
        val edit =
            assistant.skipCloser(draft.text, draft.value.selection.end.toULong()) ?: return null
        return draft.applyFormatting(edit).also { expected = it.text }
    }

    override fun close() {
        assistant.close()
    }
}

private fun ComposerDraft.applyFormatting(edit: FfiPairEdit): ComposerDraft =
    edited(
        TextFieldValue(edit.text, TextRange(edit.caretUtf16.toInt().coerceIn(0, edit.text.length)))
    )

/**
 * A transient half-surrogate must stay with the editor, never cross UniFFI's strict UTF-8 boundary.
 * Normal emoji commits remain a single scalar edit.
 */
internal fun String.validUnicode(): Boolean {
    var at = 0
    while (at < length) {
        val c = this[at++]
        if (c.isHighSurrogate()) {
            if (at >= length || !this[at++].isLowSurrogate()) return false
        } else if (c.isLowSurrogate()) return false
    }
    return true
}

/**
 * IME may temporarily expose a code-unit position inside a surrogate pair. Keep that edit native.
 */
internal fun String.validUtf16Boundary(offset: Int): Boolean =
    offset in 0..length &&
        (offset == 0 ||
            offset == length ||
            !this[offset - 1].isHighSurrogate() ||
            !this[offset].isLowSurrogate())
