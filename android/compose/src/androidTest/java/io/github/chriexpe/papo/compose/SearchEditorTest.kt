package io.github.chriexpe.papo.compose

import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import com.papo.sdk.generated.FfiTextRange
import org.junit.Assert.*
import org.junit.Test

class SearchEditorTest {
    @Test
    fun unicodeCaretCompletionReplacesTheWholeTokenAndKeepsExactlyOneSpace() {
        val value = TextFieldValue("🙂 de:an   after", TextRange(8))
        val next = applySdkSearchHint(value, SdkSearchHint(FfiTextRange(6u, 8u), "@ana", "Ana"))
        assertEquals("🙂 de:@ana after", next.text)
        assertEquals(TextRange(11), next.selection)
        val quoted = TextFieldValue("em:\"#geral\" tem:link", TextRange(8))
        assertEquals(
            "em:\"#geral\" tem:link",
            applySdkSearchHint(quoted, SdkSearchHint(FfiTextRange(3u, 11u), "\"#geral\"", "geral"))
                .text,
        )
        assertEquals(
            value,
            applySdkSearchHint(value, SdkSearchHint(FfiTextRange(6u, 90u), "@ana", "Ana")),
        )
    }
}
