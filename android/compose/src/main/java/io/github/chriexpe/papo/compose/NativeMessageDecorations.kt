package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/** Original native author prefixes, compact time and application badge; no message owner. */
internal data class MessageTextPrefix(
    val text: AnnotatedString,
    val inline: Map<String, InlineTextContent> = emptyMap(),
)

@Composable
internal fun MarkdownPrefix(prefix: MessageTextPrefix) {
    Text(
        prefix.text,
        inlineContent = prefix.inline,
        style = MaterialTheme.typography.bodyLarge,
        lineHeight = LocalMessageAppearance.current.lineHeight,
    )
}

@Composable
internal fun CompactMessageTime(time: String, show: Boolean, reply: Boolean, id: String) {
    val appearance = LocalMessageAppearance.current
    Text(
        if (show) time else "00:00",
        modifier =
            Modifier.widthIn(min = 34.dp)
                .padding(
                    top =
                        if (reply)
                            with(androidx.compose.ui.platform.LocalDensity.current) {
                                appearance.lineHeight.toDp()
                            } + 3.dp
                        else 3.dp
                )
                .testTag("compact-time-$id")
                .then(if (!show) Modifier.clearAndSetSemantics {} else Modifier),
        style = MaterialTheme.typography.labelSmall.copy(fontFeatureSettings = "tnum"),
        color = if (show) MaterialTheme.colorScheme.onSurfaceVariant else Color.Transparent,
    )
}

@Composable
internal fun AppBadge() {
    Surface(
        shape = RoundedCornerShape(5.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHighest,
    ) {
        Text(
            "APP",
            Modifier.padding(horizontal = 5.dp, vertical = 2.dp),
            style = MaterialTheme.typography.labelSmall,
            fontWeight = FontWeight.Bold,
        )
    }
}
