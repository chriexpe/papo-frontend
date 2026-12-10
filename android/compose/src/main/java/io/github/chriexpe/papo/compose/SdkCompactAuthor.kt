package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/** The original compact author and measured APP badge inside the shared rich-text paragraph. */
@Composable
internal fun sdkCompactAuthorPrefix(
    id: String,
    author: String,
    external: Boolean,
    color: Color,
    onAuthor: (() -> Unit)?,
): MessageTextPrefix {
    val action = rememberUpdatedState(onAuthor)
    val text = buildAnnotatedString {
        val style = SpanStyle(color = color, fontWeight = FontWeight.SemiBold)
        if (onAuthor == null) withStyle(style) { append(author) }
        else
            withLink(
                LinkAnnotation.Clickable("author:$id", TextLinkStyles(style)) {
                    action.value?.invoke()
                }
            ) {
                append(author)
            }
        if (external) {
            append(" ")
            appendInlineContent("compact-app-badge", "APP")
        }
        append("  ")
    }
    val inline =
        if (!external) emptyMap()
        else {
            val density = LocalDensity.current
            val badge =
                rememberTextMeasurer()
                    .measure(
                        "APP",
                        style =
                            MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.Bold),
                    )
                    .size
            val width = with(density) { (badge.width + 2 * 5.dp.roundToPx() + 2).toSp() }
            val height = with(density) { (badge.height + 2 * 2.dp.roundToPx() + 2).toSp() }
            mapOf(
                "compact-app-badge" to
                    InlineTextContent(
                        Placeholder(width, height, PlaceholderVerticalAlign.TextCenter)
                    ) {
                        AppBadge()
                    }
            )
        }
    return MessageTextPrefix(text, inline)
}
