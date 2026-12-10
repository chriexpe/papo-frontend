package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.*
import androidx.compose.ui.text.style.TextOverflow
import com.papo.sdk.generated.FfiLinkCardView
import io.github.chriexpe.papo.core.EmbedDetailsView
import io.github.chriexpe.papo.core.EmbedQuoteView
import io.github.chriexpe.papo.core.EmbedView
import java.util.Locale

internal data class EmbedPresentation(
    val author: String,
    val handle: String,
    val title: String,
    val caption: String,
    val statistics: String,
    val quote: EmbedQuoteView? = null,
)

private fun embedCount(value: ULong): String {
    val (divisor, suffix) =
        when {
            value >= 1_000_000_000UL -> 1_000_000_000.0 to "B"
            value >= 1_000_000UL -> 1_000_000.0 to "M"
            value >= 1_000UL -> 1_000.0 to "K"
            else -> return value.toString()
        }
    return String.format(Locale.ROOT, "%.1f", value.toDouble() / divisor).removeSuffix(".0") +
        suffix
}

internal fun EmbedView.presentation(extra: EmbedDetailsView? = null): EmbedPresentation =
    socialPresentation(author, title, description, extra)

/** The social reading of an SDK link card; the SDK fetches no extra details. */
internal fun FfiLinkCardView.presentation(): EmbedPresentation =
    socialPresentation(author.orEmpty(), title.orEmpty(), description.orEmpty(), null)

/**
 * Author and handle from a "Name (@handle) on Site" title, and a leading statistics line split from
 * the caption.
 */
private fun socialPresentation(
    author: String,
    title: String,
    description: String,
    extra: EmbedDetailsView?,
): EmbedPresentation {
    val socialTitle =
        Regex("^(.+?)\\s*\\((@[^()\\s]+)\\)(?:\\s+on\\s+.+)?$").matchEntire(title.trim())
    val firstLine = description.lineSequence().firstOrNull().orEmpty().trim()
    val suppliedStats =
        firstLine
            .takeIf { it.startsWith("❤️") || it.startsWith("❤") || it.startsWith("💬") }
            .orEmpty()
    val counts =
        listOf(
                "💬" to extra?.comments,
                "🔁" to extra?.shares,
                "❤️" to extra?.likes,
                "👁" to extra?.views,
            )
            .mapNotNull { (symbol, count) -> count?.let { "$symbol ${embedCount(it)}" } }
            .joinToString("   ")
    return EmbedPresentation(
        author
            .ifBlank { extra?.author.orEmpty() }
            .ifBlank { socialTitle?.groupValues?.get(1)?.trim().orEmpty() },
        extra?.handle.orEmpty().ifBlank { socialTitle?.groupValues?.get(2).orEmpty() },
        if (socialTitle != null || title == author) "" else title,
        extra?.caption
            ?: if (suppliedStats.isNotEmpty()) description.substringAfter('\n', "").trim()
            else description.trim(),
        counts.ifBlank { suppliedStats },
        extra?.quote,
    )
}

@Composable
internal fun EmbedCaption(
    text: String,
    style: TextStyle = MaterialTheme.typography.bodyMedium,
    maxLines: Int = Int.MAX_VALUE,
    modifier: Modifier = Modifier,
) {
    val handler = LocalUriHandler.current
    val color = MaterialTheme.colorScheme.primary
    val annotated =
        remember(text, color, handler) {
            buildAnnotatedString {
                append(text)
                messageLinks(text).forEach { link ->
                    addLink(
                        LinkAnnotation.Clickable(
                            link.url,
                            TextLinkStyles(SpanStyle(color = color)),
                        ) {
                            handler.openUri(link.url)
                        },
                        link.start,
                        link.end,
                    )
                }
            }
        }
    Text(
        annotated,
        style = style,
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
        modifier = modifier,
    )
}
