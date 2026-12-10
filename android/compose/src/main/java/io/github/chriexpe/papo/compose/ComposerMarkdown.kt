package io.github.chriexpe.papo.compose

import androidx.compose.material3.Typography
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import com.papo.sdk.generated.FfiPreviewKind
import com.papo.sdk.generated.analyzeComposer

/** One preview style over a UTF-16 range of the draft, as the SDK's composer analysis gave it. */
internal data class ComposerMarkdownSpan(
    val kind: String,
    val start: Int,
    val end: Int,
    val level: Int = 0,
)

@Composable
internal fun rememberComposerMarkdown(draft: ComposerDraft): List<ComposerMarkdownSpan> =
    remember(draft.text, draft.mentions) { composerMarkdownSpans(draft) }

/**
 * The SDK's shared composer analysis: bound mentions are passed as bindings, so a display name's
 * Markdown punctuation cannot format the rest of the draft.
 */
internal fun composerMarkdownSpans(draft: ComposerDraft): List<ComposerMarkdownSpan> {
    if (!draft.text.validUnicode()) return emptyList()
    val bindings = draft.mentions.filter { it.valid(draft.text) }.map { it.binding(draft.text) }
    val analysis =
        runCatching {
            analyzeComposer(draft.text, draft.value.selection.end.toULong(), bindings)
        }
            .getOrNull() ?: return emptyList()
    return analysis.preview.mapNotNull { span ->
        val start = span.range.start.toInt()
        val end = span.range.end.toInt()
        when (val kind = span.kind) {
            is FfiPreviewKind.Heading ->
                ComposerMarkdownSpan("heading", start, end, kind.level.toInt())
            FfiPreviewKind.Bold -> ComposerMarkdownSpan("bold", start, end)
            FfiPreviewKind.Italic -> ComposerMarkdownSpan("italic", start, end)
            FfiPreviewKind.Strikethrough -> ComposerMarkdownSpan("strike", start, end)
            FfiPreviewKind.Code -> ComposerMarkdownSpan("code", start, end)
            FfiPreviewKind.CodeBlock -> ComposerMarkdownSpan("code-block", start, end)
            FfiPreviewKind.Link -> ComposerMarkdownSpan("link", start, end)
            FfiPreviewKind.BlockQuote -> ComposerMarkdownSpan("quote", start, end)
            else -> null
        }
    }
}

/**
 * Visual spans only: delimiters, native selection, IME composition and sent Markdown stay intact.
 */
internal fun AnnotatedString.Builder.addComposerMarkdown(
    spans: List<ComposerMarkdownSpan>,
    offset: (Int) -> Int,
    typography: Typography,
    color: Color,
    codeBackground: Color,
    quoteColor: Color,
) {
    spans.forEach { span ->
        val start = offset(span.start)
        val end = offset(span.end)
        if (start >= end) return@forEach
        val style =
            when (span.kind) {
                "heading" -> {
                    val heading =
                        when (span.level) {
                            1 -> typography.headlineSmall
                            2 -> typography.titleLarge
                            3 -> typography.titleMedium
                            else -> typography.titleSmall
                        }.copy(fontWeight = FontWeight.Bold)
                    // Inline size changes keep the editor's existing line breaks. Paragraph
                    // annotations would create an additional break around a styled heading.
                    heading.toSpanStyle()
                }
                "bold" -> SpanStyle(fontWeight = FontWeight.Bold)
                "italic" -> SpanStyle(fontStyle = FontStyle.Italic)
                "strike" -> SpanStyle(textDecoration = TextDecoration.LineThrough)
                "code",
                "code-block" ->
                    SpanStyle(fontFamily = FontFamily.Monospace, background = codeBackground)
                "link" -> SpanStyle(color = color)
                "quote" -> SpanStyle(color = quoteColor)
                else -> return@forEach
            }
        addStyle(style, start, end)
    }
}
