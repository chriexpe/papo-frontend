package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*

/** Viewer display fields from one admitted shared card; no provider handles or media authority. */
internal data class SdkEmbedContext(
    val author: String?,
    val title: String?,
    val description: String?,
    val provider: String?,
    val footer: String?,
    val page: FfiPageLink?,
)

internal fun FfiLinkCardView.nativeContext() =
    SdkEmbedContext(author, title, description, provider, footer, page)

@Composable
internal fun SdkSocialEmbedCard(card: FfiLinkCardView, media: @Composable () -> Unit) {
    Surface(
        Modifier.fillMaxWidth().testTag("social-embed-${card.embedId}"),
        shape = RoundedCornerShape(20.dp),
        color = MaterialTheme.colorScheme.surfaceContainer,
    ) {
        Column(
            verticalArrangement = Arrangement.spacedBy(14.dp),
            modifier = Modifier.padding(14.dp),
        ) {
            SdkEmbedAuthor(card.author)
            card.title?.let { SdkEmbedCaption(it, MaterialTheme.typography.titleSmall) }
            card.description?.let { SdkEmbedCaption(it) }
            card.fields.forEach { field ->
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(field.label, style = MaterialTheme.typography.labelLarge)
                    SdkEmbedCaption(field.value)
                }
            }
            media()
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    listOfNotNull(card.provider, card.footer)
                        .filter(String::isNotBlank)
                        .distinct()
                        .joinToString(" · "),
                    modifier = Modifier.weight(1f),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                SdkEmbedOriginalLink(card.page)
            }
        }
    }
}

/** Preserve the native plain caption, marking only destinations admitted by the shared parser. */
@Composable
internal fun SdkEmbedCaption(
    text: String,
    style: TextStyle = MaterialTheme.typography.bodyMedium,
    maxLines: Int = Int.MAX_VALUE,
) {
    val links = remember(text) { parseMessageContent(text).use { sdkMessageLinks(it.blocks()) } }
    val color = MaterialTheme.colorScheme.primary
    val annotated =
        remember(text, links, color) {
            buildAnnotatedString {
                append(text)
                links.forEach { link ->
                    var from = text.indexOf(link)
                    while (from >= 0) {
                        addLink(
                            LinkAnnotation.Url(link, TextLinkStyles(SpanStyle(color = color))),
                            from,
                            from + link.length,
                        )
                        from = text.indexOf(link, from + link.length)
                    }
                }
            }
        }
    Text(annotated, style = style, maxLines = maxLines, overflow = TextOverflow.Ellipsis)
}

@Composable
private fun SdkEmbedAuthor(author: String?) {
    if (author.isNullOrBlank()) return
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(
            Modifier.size(36.dp)
                .clip(CircleShape)
                .background(MaterialTheme.colorScheme.surfaceContainerHighest),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                author.substring(0, author.offsetByCodePoints(0, 1)).uppercase(),
                style = MaterialTheme.typography.titleSmall,
                color = MaterialTheme.colorScheme.primary,
            )
        }
        Text(
            author,
            Modifier.weight(1f),
            style = MaterialTheme.typography.titleSmall,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun SdkEmbedOriginalLink(page: FfiPageLink?) {
    if (page == null) return
    val handler = LocalUriHandler.current
    IconButton(onClick = { runCatching { handler.openUri(page.address) } }) {
        Icon(Icons.AutoMirrored.Outlined.OpenInNew, ui(R.string.open_original))
    }
}

/** Original compact/full-height gradient and detail locations over the native video player. */
@Composable
internal fun BoxScope.SdkEmbedVideoOverlay(context: SdkEmbedContext) {
    BoxWithConstraints(Modifier.matchParentSize()) {
        val compact = maxHeight < 400.dp
        Column(
            Modifier.align(if (compact) Alignment.TopStart else Alignment.BottomStart)
                .fillMaxWidth()
                .background(
                    Brush.verticalGradient(
                        if (compact) listOf(Color.Black.copy(alpha = .75f), Color.Transparent)
                        else listOf(Color.Transparent, Color.Black.copy(alpha = .82f))
                    )
                )
                .padding(
                    start = 18.dp,
                    end = if (compact) 130.dp else 18.dp,
                    top = if (compact) 16.dp else 36.dp,
                    bottom = if (compact) 20.dp else 104.dp,
                )
                .testTag("viewer-embed-details"),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            SdkEmbedAuthor(context.author)
            context.title?.let { SdkEmbedCaption(it, MaterialTheme.typography.titleSmall, 2) }
            if (!compact) {
                context.description?.let { SdkEmbedCaption(it, maxLines = 3) }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                        context.provider?.let {
                            Text(
                                it,
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                    SdkEmbedOriginalLink(context.page)
                }
            }
        }
    }
}
