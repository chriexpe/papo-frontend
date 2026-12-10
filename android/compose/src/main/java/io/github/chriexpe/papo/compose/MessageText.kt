package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.papo.sdk.generated.FfiBlock
import com.papo.sdk.generated.FfiInline
import com.papo.sdk.generated.FfiMentionTarget
import com.papo.sdk.generated.FfiTableAlignment
import com.papo.sdk.generated.FfiTextStyle
import kotlinx.coroutines.launch

internal data class MessageTextPrefix(
    val text: AnnotatedString,
    val inline: Map<String, InlineTextContent> = emptyMap(),
)

/**
 * A message's text from the SDK's parsed content tree: no parsing, link detection or emoji lookup
 * happens here. Rich text is laid out from the tree the timeline already carries, so reading
 * boundaries see the final layout immediately.
 */
@Composable
internal fun MessageText(
    blocks: List<FfiBlock>,
    onActions: () -> Unit = {},
    prefix: MessageTextPrefix? = null,
) {
    val leadsWithText = blocks.firstOrNull() is FfiBlock.Paragraph
    if (prefix != null && !leadsWithText) MarkdownPrefix(prefix)
    MarkdownBlocks(blocks, onActions, prefix = prefix.takeIf { leadsWithText })
}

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
private fun MarkdownBlocks(
    blocks: List<FfiBlock>,
    onActions: () -> Unit,
    depth: Int = 0,
    prefix: MessageTextPrefix? = null,
) {
    if (depth > 64) return
    val bodyStyle =
        MaterialTheme.typography.bodyLarge.copy(
            lineHeight = LocalMessageAppearance.current.lineHeight
        )
    Column(verticalArrangement = Arrangement.spacedBy(LocalMessageAppearance.current.contentGap)) {
        blocks.forEachIndexed { index, block ->
            val first = prefix.takeIf { index == 0 }
            when (block) {
                is FfiBlock.Paragraph -> MarkdownInline(block.inlines, bodyStyle, prefix = first)
                is FfiBlock.Heading ->
                    MarkdownInline(
                        block.inlines,
                        when (block.level.toInt()) {
                            1 -> MaterialTheme.typography.headlineSmall
                            2 -> MaterialTheme.typography.titleLarge
                            3 -> MaterialTheme.typography.titleMedium
                            else -> MaterialTheme.typography.titleSmall
                        }.copy(fontWeight = FontWeight.Bold),
                        prefix = first,
                    )
                is FfiBlock.Quote -> {
                    val border = MaterialTheme.colorScheme.outlineVariant
                    Box(
                        Modifier.fillMaxWidth()
                            .drawBehind {
                                drawLine(border, Offset.Zero, Offset(0f, size.height), 3.dp.toPx())
                            }
                            .padding(start = 12.dp)
                    ) {
                        MarkdownBlocks(block.blocks, onActions, depth + 1)
                    }
                }
                is FfiBlock.ListBlock ->
                    Column(
                        verticalArrangement =
                            Arrangement.spacedBy(LocalMessageAppearance.current.contentGap)
                    ) {
                        block.items.forEachIndexed { offset, item ->
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                Text(
                                    if (item.task != null) {
                                        if (item.task == true) "☑" else "☐"
                                    } else block.start?.let { "${it + offset.toULong()}." } ?: "•",
                                    modifier = Modifier.widthIn(min = 18.dp),
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    style = bodyStyle,
                                )
                                Box(Modifier.weight(1f)) {
                                    MarkdownBlocks(item.blocks, onActions, depth + 1)
                                }
                            }
                        }
                    }
                is FfiBlock.Code -> MarkdownCode(block.text, block.info.orEmpty())
                FfiBlock.Rule -> HorizontalDivider(Modifier.padding(vertical = 8.dp))
                FfiBlock.BlankLine -> Spacer(Modifier.height(8.dp))
                is FfiBlock.Table ->
                    Column(
                        Modifier.fillMaxWidth()
                            .horizontalScroll(rememberScrollState())
                            .background(
                                MaterialTheme.colorScheme.surfaceContainer,
                                RoundedCornerShape(8.dp),
                            )
                            .padding(6.dp)
                    ) {
                        (listOf(block.header) + block.rows).forEachIndexed { rowIndex, row ->
                            Row {
                                row.cells.forEachIndexed { column, cell ->
                                    Box(Modifier.width(160.dp).padding(8.dp)) {
                                        MarkdownInline(
                                            cell.inlines,
                                            MaterialTheme.typography.bodyMedium.copy(
                                                fontWeight =
                                                    if (rowIndex == 0) FontWeight.Bold
                                                    else FontWeight.Normal
                                            ),
                                            textAlign =
                                                when (block.alignments.getOrNull(column)) {
                                                    FfiTableAlignment.CENTER -> TextAlign.Center
                                                    FfiTableAlignment.RIGHT -> TextAlign.End
                                                    else -> TextAlign.Start
                                                },
                                        )
                                    }
                                }
                            }
                            if (rowIndex == 0) HorizontalDivider()
                        }
                    }
            }
        }
    }
}

@Composable
private fun MarkdownCode(text: String, language: String) {
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    Column(
        Modifier.fillMaxWidth()
            .testTag("markdown-code")
            .background(MaterialTheme.colorScheme.surfaceContainer, RoundedCornerShape(12.dp))
            .padding(horizontal = 12.dp, vertical = 4.dp)
    ) {
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                language,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            IconButton(
                onClick = {
                    scope.launch {
                        clipboard.setClipEntry(
                            ClipEntry(
                                android.content.ClipData.newPlainText(ui(R.string.code), text)
                            )
                        )
                    }
                }
            ) {
                Icon(Icons.Outlined.ContentCopy, ui(R.string.copy_code), Modifier.size(18.dp))
            }
        }
        Text(
            text.trimEnd('\n'),
            modifier = Modifier.horizontalScroll(rememberScrollState()).padding(bottom = 8.dp),
            fontFamily = FontFamily.Monospace,
            style = MaterialTheme.typography.bodyMedium,
            softWrap = false,
        )
    }
}

/**
 * One run of inline content. Mentions take the shown account's member names, custom emoji its
 * catalog pictures, and links stay exactly as the SDK admitted them. A spoiler is concealed until
 * tapped, then stays revealed for this composition.
 */
@Composable
private fun MarkdownInline(
    inlines: List<FfiInline>,
    style: TextStyle,
    textAlign: TextAlign = TextAlign.Start,
    prefix: MessageTextPrefix? = null,
) {
    val scope = LocalAccountScope.current
    val openProfile by rememberUpdatedState(LocalOpenProfile.current)
    val color = MaterialTheme.colorScheme.primary
    val codeColor = MaterialTheme.colorScheme.surfaceContainerHighest
    val concealed = MaterialTheme.colorScheme.onSurfaceVariant
    var revealed by remember(inlines) { mutableStateOf(emptySet<Int>()) }
    if (prefix == null && inlines.all { it is FfiInline.Text && it.text.isBlank() }) return
    val emojis = inlines.flatMap { it.customEmoji() }
    val jumbo =
        !LocalMessageAppearance.current.extraCompact &&
            prefix == null &&
            emojis.size in 1..3 &&
            inlines.all {
                it is FfiInline.CustomEmoji || (it is FfiInline.Text && it.text.isBlank())
            }
    val size = if (jumbo) 72.sp else 24.sp
    val inline =
        prefix?.inline.orEmpty() +
            emojis.associate { emoji ->
                emoji.id to
                    InlineTextContent(
                        Placeholder(size, size, PlaceholderVerticalAlign.TextCenter)
                    ) {
                        Box(
                            Modifier.fillMaxSize().testTag("message-sticker-${emoji.id}"),
                            contentAlignment = Alignment.Center,
                        ) {
                            CustomEmojiGlyph(emoji.id, emoji.raw, if (jumbo) 72 else 24)
                        }
                    }
            }
    val annotated = buildAnnotatedString {
        prefix?.let { append(it.text) }
        var spoiler = 0
        fun SpanStyle.of(style: FfiTextStyle) =
            merge(
                SpanStyle(
                    fontWeight = if (style.bold) FontWeight.Bold else null,
                    fontStyle = if (style.italic) FontStyle.Italic else null,
                    textDecoration = if (style.strikethrough) TextDecoration.LineThrough else null,
                )
            )
        fun appendAll(parts: List<FfiInline>, hidden: Boolean) {
            val hiding =
                if (hidden) SpanStyle(color = Color.Transparent, background = concealed)
                else SpanStyle()
            parts.forEach { part ->
                when (part) {
                    is FfiInline.Text ->
                        withStyle(hiding.of(part.style)) {
                            val href = part.link?.let { markdownHref("", it) }
                            if (href != null && !hidden)
                                withLink(
                                    LinkAnnotation.Url(
                                        href,
                                        TextLinkStyles(SpanStyle(color = color)),
                                    )
                                ) {
                                    append(part.text)
                                }
                            else append(part.text)
                        }
                    is FfiInline.Code ->
                        withStyle(
                            hiding.merge(
                                SpanStyle(fontFamily = FontFamily.Monospace, background = codeColor)
                            )
                        ) {
                            append(part.text)
                        }
                    FfiInline.LineBreak -> append("\n")
                    is FfiInline.Mention ->
                        when (val target = part.target) {
                            is FfiMentionTarget.User -> {
                                val name = scope?.memberName(target.userId)
                                val text = name?.let { "@$it" } ?: part.raw
                                if (hidden) withStyle(hiding) { append(text) }
                                else
                                    withLink(
                                        LinkAnnotation.Clickable(
                                            "profile:${target.userId}",
                                            TextLinkStyles(
                                                SpanStyle(
                                                    color = color,
                                                    fontWeight = FontWeight.Bold,
                                                )
                                            ),
                                        ) {
                                            openProfile(target.userId)
                                        }
                                    ) {
                                        append(text)
                                    }
                            }
                            FfiMentionTarget.Everyone ->
                                withStyle(
                                    if (hidden) hiding
                                    else
                                        SpanStyle(
                                            fontWeight = FontWeight.Bold,
                                            color = color,
                                            background = color.copy(alpha = .12f),
                                        )
                                ) {
                                    append(part.raw)
                                }
                        }
                    is FfiInline.CustomEmoji ->
                        if (hidden) withStyle(hiding) { append(part.raw) }
                        else appendInlineContent(part.id, part.raw)
                    is FfiInline.Spoiler -> {
                        val index = spoiler++
                        val shut = index !in revealed
                        if (shut)
                            withLink(
                                LinkAnnotation.Clickable("spoiler:$index") {
                                    revealed = revealed + index
                                }
                            ) {
                                appendAll(part.children, hidden = true)
                            }
                        else appendAll(part.children, hidden)
                    }
                }
            }
        }
        appendAll(inlines, hidden = false)
    }
    Text(
        annotated,
        inlineContent = inline,
        style = style,
        lineHeight = if (jumbo) 80.sp else style.lineHeight,
        textAlign = textAlign,
        modifier =
            Modifier.then(if (textAlign != TextAlign.Start) Modifier.fillMaxWidth() else Modifier),
    )
}

/** Custom emoji anywhere in this run, spoilers included. */
private fun FfiInline.customEmoji(): List<FfiInline.CustomEmoji> =
    when (this) {
        is FfiInline.CustomEmoji -> listOf(this)
        is FfiInline.Spoiler -> children.flatMap { it.customEmoji() }
        else -> emptyList()
    }

/** Recheck the final resolved scheme before handing anything to Android. */
internal fun markdownHref(server: String, href: String): String? = runCatching {
    if (href.isBlank()) return null
    val target = java.net.URI(href)
    val resolved =
        if (href.startsWith('/') || href.startsWith('#'))
            java.net.URI(server.trimEnd('/') + "/").resolve(target)
        else target
    resolved.toString().takeIf {
        resolved.scheme?.lowercase() in setOf("http", "https", "mailto") &&
            (resolved.scheme.equals("mailto", true) || isPublicLink(it))
    }
}
    .getOrNull()

/**
 * A server's custom emoji from the shown account's catalog. Until its picture loads, or when the
 * catalog does not have it, the emoji's own text stands.
 */
@Composable
internal fun CustomEmojiGlyph(id: String, raw: String, size: Int) {
    val scope = LocalAccountScope.current
    val emoji = scope?.customEmoji(id)
    val image = emoji?.let { scope.emojiImage(it) }
    val context = androidx.compose.ui.platform.LocalContext.current
    var loaded by remember(image) { mutableStateOf(false) }
    Box(Modifier.size(size.dp), contentAlignment = Alignment.Center) {
        if (!loaded)
            Text(
                emoji?.let { ":${it.name}:" } ?: raw,
                style = MaterialTheme.typography.labelSmall,
                maxLines = 1,
            )
        if (image != null)
            ManagedAsyncImage(
                model = image,
                description = ":${emoji.name}:",
                imageLoader = MediaImages.loader(context),
                modifier = Modifier.matchParentSize(),
                contentScale = androidx.compose.ui.layout.ContentScale.Fit,
                retentionKey = "emoji/${image.identity}/$size",
                onSuccess = { loaded = true },
                onError = { loaded = false },
            )
    }
}
