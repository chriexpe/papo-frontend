@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.*
import java.text.SimpleDateFormat
import java.util.Date

/** Original message/result action sheet; every enabled mutation comes from shared presentation. */
@Composable
internal fun SdkMessageActionSheet(
    owner: SdkSessionOwner,
    selected: SdkSelectedMessage,
    message: FfiMessage,
    facts: FfiMessagePresentation?,
    pinned: Boolean?,
    members: List<FfiMemberItem>,
    failed: Boolean,
    reactions: SdkReactionActions,
    onDismiss: () -> Unit,
) {
    val clipboard = LocalClipboardManager.current
    val view = remember(message) { message.snapshot() }
    val catalog by rememberSdkEmojiCatalog(owner)
    val catalogView = remember(catalog) { catalog?.snapshot() }
    val expressions by (LocalSdkExpressions.current ?: rememberSdkExpressions(owner))
    val text = (facts?.pending?.kind as? FfiOperationKind.Edit)?.content ?: view.content.orEmpty()
    val content =
        remember(text, catalog) {
            catalog?.parse(text) ?: parseMessageContent(text)
        }
    DisposableEffect(content) { onDispose { content.close() } }
    val pin: SdkPinActionState =
        viewModel(owner, "pin-action/${view.channelId}/${view.id}") { SdkPinActionState(owner) }
    val beforePin = remember { pin.acknowledged }
    LaunchedEffect(pin.acknowledged, pin.busy) {
        if (pin.acknowledged > beforePin && !pin.busy && pin.error == null) onDismiss()
    }
    val quick =
        remember(catalog, expressions.library) {
            val library = expressions.library
            if (catalog == null || library == null) emptyList()
            else {
                val favorite =
                    library.favorites.mapNotNull { saved ->
                        val id =
                            (saved.id as? FfiExpressionId.Sticker)?.id ?: return@mapNotNull null
                        catalogView
                            ?.emojis
                            ?.firstOrNull { it.id == id }
                            ?.let(FfiEmojiSuggestion::Custom)
                    }
                favorite +
                    catalog!!
                        .quickReactions(library.emojiUsage, (favorite.size + 5).toUInt())
                        .mapNotNull { it.suggestion(catalogView) }
                        .filter { next -> favorite.none { it.reaction() == next.reaction() } }
                        .take(5)
            }
        }
    ModalBottomSheet(onDismissRequest = { if (!pin.busy) onDismiss() }) {
        Column(
            Modifier.navigationBarsPadding()
                .heightIn(max = 640.dp)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp)
        ) {
            val name = sdkAuthorName(view.author, members)
            val date =
                remember(view.createdAt, AppLanguage.locale) {
                    sdkMessageTime(view.createdAt)
                        ?.let {
                            SimpleDateFormat("dd MMM yyyy · HH:mm", AppLanguage.locale)
                                .format(Date(it))
                        }
                        .orEmpty()
                }
            Text(
                if (selected.result) name else "$name · $date",
                style =
                    if (selected.result) MaterialTheme.typography.titleMedium
                    else MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier =
                    Modifier.padding(
                        horizontal = 16.dp,
                        vertical = if (selected.result) 16.dp else 8.dp,
                    ),
            )
            if (!selected.result) {
                Text(
                    sdkSnippetText(message.snippet(content), members),
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier =
                        Modifier.padding(horizontal = 16.dp, vertical = 12.dp)
                            .testTag("message-actions-preview"),
                )
                if (facts?.actions?.react == true)
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        LazyRow(
                            Modifier.weight(1f),
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            items(quick, key = { it.reaction() }) { emoji ->
                                val token =
                                    when (emoji) {
                                        is FfiEmojiSuggestion.Custom -> ":${emoji.emoji.name}:"
                                        is FfiEmojiSuggestion.Unicode -> emoji.emoji.glyph
                                    }
                                IconButton(
                                    onClick = {
                                        reactions.toggle(message, emoji.reaction())
                                        onDismiss()
                                    },
                                    modifier =
                                        Modifier.semantics {
                                            contentDescription = ui(R.string.react_with_1_s, token)
                                        },
                                ) {
                                    SdkEmojiGlyph(owner, emoji, 28)
                                }
                            }
                        }
                        IconButton(onClick = { selected.panel = SdkMessagePanel.Emoji }) {
                            Icon(Icons.Outlined.AddReaction, ui(R.string.more_reactions))
                        }
                    }
                if (facts?.actions?.reply == true && selected.onReply != null)
                    SheetAction(ui(R.string.reply), Icons.Outlined.Reply) {
                        selected.onReply.invoke(message)
                        onDismiss()
                    }
            }
            facts
                ?.actions
                ?.pin
                ?.takeUnless { it == FfiPinChange.UNSUPPORTED }
                ?.let { change ->
                    ListItem(
                        headlineContent = {
                            Text(
                                ui(
                                    if (change == FfiPinChange.UNPIN) R.string.unpin_message
                                    else R.string.pin_message
                                )
                            )
                        },
                        leadingContent = { Icon(Icons.Outlined.PushPin, null) },
                        trailingContent =
                            if (pin.busy)
                                ({
                                    CircularProgressIndicator(
                                        Modifier.size(20.dp),
                                        strokeWidth = 2.dp,
                                    )
                                })
                            else null,
                        supportingContent =
                            pin.error?.let { error ->
                                ({ Text(ui(error), color = MaterialTheme.colorScheme.error) })
                            },
                        modifier =
                            Modifier.clip(RoundedCornerShape(16.dp)).clickable(
                                enabled = !pin.busy && !pin.uncertain
                            ) {
                                pin.submit(message, pinned, change)
                            },
                    )
                }
            if (selected.result || facts != null)
                SheetAction(ui(R.string.copy_text), Icons.Outlined.ContentCopy) {
                    clipboard.setText(AnnotatedString(text))
                    onDismiss()
                }
            SdkMessageLinkActions(message, content)
            if (!selected.result && facts?.actions?.edit == true && selected.onEdit != null)
                SheetAction(
                    ui(
                        if (selected.embedId == null) R.string.edit_message else R.string.edit_embed
                    ),
                    Icons.Outlined.Edit,
                ) {
                    if (selected.embedId != null) selected.panel = SdkMessagePanel.Embeds
                    else {
                        selected.onEdit.invoke(message)
                        onDismiss()
                    }
                }
            if (facts?.actions?.delete != null && facts.actions.delete != FfiDeleteAs.UNSUPPORTED)
                SheetAction(ui(R.string.delete_message), Icons.Outlined.DeleteOutline) {
                    selected.panel = SdkMessagePanel.Delete
                }
            SdkPendingChangeActions(owner, facts?.pending, onDismiss)
            if (failed)
                Text(
                    ui(R.string.conversation_unavailable),
                    Modifier.padding(16.dp),
                    color = MaterialTheme.colorScheme.error,
                )
            else if (facts == null)
                CircularProgressIndicator(Modifier.padding(16.dp).size(18.dp), strokeWidth = 2.dp)
            Spacer(Modifier.height(16.dp))
        }
    }
}

/**
 * Only destinations already admitted by shared parsed content or link-card projection are shown.
 */
@Composable
private fun SdkMessageLinkActions(message: FfiMessage, content: FfiContent) {
    val clipboard = LocalClipboardManager.current
    val links =
        remember(message, content) {
            val links = linkedSetOf<String>()
            fun inlines(values: List<FfiInline>) {
                values.forEach { value ->
                    when (value) {
                        is FfiInline.Text -> value.link?.let(links::add)
                        is FfiInline.Spoiler ->
                            Unit // Copy-link rows must not disclose concealed destinations.
                        else -> Unit
                    }
                }
            }
            fun blocks(values: List<FfiBlock>) {
                values.forEach { value ->
                    when (value) {
                        is FfiBlock.Paragraph -> inlines(value.inlines)
                        is FfiBlock.Heading -> inlines(value.inlines)
                        is FfiBlock.Quote -> blocks(value.blocks)
                        is FfiBlock.ListBlock -> value.items.forEach { blocks(it.blocks) }
                        is FfiBlock.Table ->
                            (listOf(value.header) + value.rows).forEach { row ->
                                row.cells.forEach { inlines(it.inlines) }
                            }
                        else -> Unit
                    }
                }
            }
            blocks(content.blocks())
            message.linkPreviews().forEach { preview ->
                when (preview) {
                    is FfiLinkPreview.Media -> preview.page?.address?.let(links::add)
                    is FfiLinkPreview.Card ->
                        preview.card.use { card ->
                            val view = card.snapshot()
                            view.page?.address?.let(links::add)
                            (view.video as? FfiCardVideo.Provider)?.player?.close()
                            view.track?.close()
                        }
                }
            }
            links.toList()
        }
    var copied by remember(message) { mutableStateOf<String?>(null) }
    links.forEach { url ->
        ListItem(
            headlineContent = {
                Text(
                    url,
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.bodySmall,
                )
            },
            supportingContent = if (copied == url) ({ Text(ui(R.string.copied_url)) }) else null,
            trailingContent = {
                IconButton(
                    onClick = {
                        clipboard.setText(AnnotatedString(url))
                        copied = url
                    }
                ) {
                    Icon(Icons.Outlined.ContentCopy, ui(R.string.copy_url_1_s, url))
                }
            },
        )
    }
}
