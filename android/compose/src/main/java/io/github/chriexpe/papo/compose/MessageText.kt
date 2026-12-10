package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.launch

internal data class MessageTextPrefix(
    val text: AnnotatedString,
    val inline: Map<String, InlineTextContent> = emptyMap(),
)

/** Draw the exact shared tree; parsing, token membership and link admission remain in the SDK. */
@Composable
internal fun MessageText(
    content: FfiContent,
    session: FfiSession,
    members: List<FfiMemberItem>,
    prefix: MessageTextPrefix? = null,
    onProfile: (String) -> Unit = {},
    onSticker: (String) -> Unit = {},
) {
    val blocks = remember(content) { content.blocks() }
    MessageBlocks(blocks, session, members, prefix, onProfile, onSticker)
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
internal fun MessageBlocks(
    blocks: List<FfiBlock>,
    session: FfiSession,
    members: List<FfiMemberItem>,
    prefix: MessageTextPrefix? = null,
    onProfile: (String) -> Unit = {},
    onSticker: (String) -> Unit = {},
) {
    Column(verticalArrangement = Arrangement.spacedBy(LocalMessageAppearance.current.contentGap)) {
        if (prefix != null && blocks.firstOrNull() !is FfiBlock.Paragraph) MarkdownPrefix(prefix)
        blocks.forEachIndexed { index, block ->
            when (block) {
                is FfiBlock.Paragraph ->
                    MessageInlines(
                        block.inlines,
                        session,
                        members,
                        prefix = prefix.takeIf { index == 0 },
                        onProfile = onProfile,
                        onSticker = onSticker,
                    )
                is FfiBlock.Heading ->
                    MessageInlines(
                        block.inlines,
                        session,
                        members,
                        style =
                            when (block.level.toInt()) {
                                1 -> MaterialTheme.typography.headlineSmall
                                2 -> MaterialTheme.typography.titleLarge
                                3 -> MaterialTheme.typography.titleMedium
                                else -> MaterialTheme.typography.titleSmall
                            }.copy(fontWeight = FontWeight.Bold),
                        onProfile = onProfile,
                        onSticker = onSticker,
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
                        MessageBlocks(
                            block.blocks,
                            session,
                            members,
                            onProfile = onProfile,
                            onSticker = onSticker,
                        )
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
                                    item.task?.let { if (it) "☑" else "☐" }
                                        ?: block.start?.let { "${it + offset.toULong()}." }
                                        ?: "•",
                                    Modifier.widthIn(min = 18.dp),
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    style =
                                        MaterialTheme.typography.bodyLarge.copy(
                                            lineHeight = LocalMessageAppearance.current.lineHeight
                                        ),
                                )
                                Box(Modifier.weight(1f)) {
                                    MessageBlocks(
                                        item.blocks,
                                        session,
                                        members,
                                        onProfile = onProfile,
                                        onSticker = onSticker,
                                    )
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
                                        MessageInlines(
                                            cell.inlines,
                                            session,
                                            members,
                                            style =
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
                                            onProfile = onProfile,
                                            onSticker = onSticker,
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
internal fun MarkdownCode(text: String, language: String) {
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
