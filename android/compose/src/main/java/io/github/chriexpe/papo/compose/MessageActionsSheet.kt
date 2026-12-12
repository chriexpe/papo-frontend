@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.Reply
import androidx.compose.material.icons.outlined.AddReaction
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.SentimentSatisfiedAlt
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.papo.sdk.generated.FfiBlock
import com.papo.sdk.generated.FfiDeleteAs
import com.papo.sdk.generated.FfiInline
import com.papo.sdk.generated.FfiMessagePresentation
import com.papo.sdk.generated.FfiMessageTarget
import com.papo.sdk.generated.FfiOperationKind
import com.papo.sdk.generated.FfiPinChange
import com.papo.sdk.generated.FfiReactionEmoji
import com.papo.sdk.generated.FfiReactionIntent
import com.papo.sdk.generated.FfiRetryDecision
import java.text.SimpleDateFormat
import java.util.Date
import java.util.UUID
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.launch

/** A reaction chip's emoji as the SDK names it. */
internal fun MessageReaction.emoji(): FfiReactionEmoji =
    emojiId?.let { FfiReactionEmoji.Custom(it) } ?: FfiReactionEmoji.Unicode(unicode.orEmpty())

/**
 * Adds or removes this account's [emoji] on a message. The SDK queues it durably and coalesces a
 * quick toggle back; the row shows the result when the server confirms it.
 */
internal suspend fun AccountScope.setReaction(
    channelId: String,
    messageId: String,
    emoji: FfiReactionEmoji,
    add: Boolean,
) {
    runCatching {
        session
            .reactions()
            .set(
                FfiReactionIntent(
                    channelId,
                    FfiMessageTarget.Remote(messageId),
                    emoji,
                    add,
                    UUID.randomUUID().toString(),
                    nowMicros(),
                )
            )
    }
}

/** What the sheet asks the screen to do after it closes. */
internal sealed interface MessageSheetResult {
    data class Reply(val id: String) : MessageSheetResult

    data class Edit(val message: MessageItem) : MessageSheetResult

    /** Edit the message's custom cards, starting at the one at [index]. */
    data class EditEmbeds(val message: MessageItem, val index: Int) : MessageSheetResult

    data class Delete(val message: MessageItem, val by: FfiDeleteAs) : MessageSheetResult

    data class Reactions(val message: MessageItem) : MessageSheetResult

    data class Retry(val message: MessageItem) : MessageSheetResult

    data class MoreReactions(val id: String) : MessageSheetResult
}

/**
 * A message's actions, in the established layout: who and when, a preview, the quick reactions,
 * then Reply, Edit, Pin, Reactions, Copy text, its links, and Delete. Only what the SDK says this
 * account may do is listed (an item it may not use is left out, as desktop does); an unsent message
 * offers Retry and Discard.
 */
@Composable
internal fun MessageActionsSheet(
    scope: AccountScope,
    channelId: String,
    message: MessageItem,
    pins: ConversationPins,
    /** The embed whose card was long pressed, if one was. */
    embed: String? = null,
    onDismiss: () -> Unit,
    onResult: (MessageSheetResult) -> Unit,
) {
    // As before: a custom card's long press makes Edit edit that card; a link card is text's.
    val cardIndex =
        remember(message.message, embed) {
            embed?.let { id ->
                message.message
                    ?.snapshot()
                    ?.embeds
                    .orEmpty()
                    .filter { it.sourceType == "custom" }
                    .indexOfFirst { it.id == id }
                    .takeIf { it >= 0 }
            }
        }
    val clipboard = LocalClipboardManager.current
    val coroutines = rememberCoroutineScope()
    val pinned = pins.pinned(message.id)
    val presentation by
        produceState<FfiMessagePresentation?>(null, message.message, pinned) {
            val source = message.message
            value =
                if (source == null || message.pending) null
                else runCatching { scope.session.messagePresentation(source, pinned) }.getOrNull()
        }
    val actions = presentation?.actions
    fun finish(result: MessageSheetResult) {
        onDismiss()
        onResult(result)
    }
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            Modifier.navigationBarsPadding()
                .heightIn(max = 640.dp)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp)
        ) {
            val time =
                remember(message.atMillis, AppLanguage.locale) {
                    SimpleDateFormat("dd MMM yyyy · HH:mm", AppLanguage.locale)
                        .format(Date(message.atMillis))
                }
            Text(
                "${message.authorName()} · $time",
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            )
            Text(
                message.source,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier =
                    Modifier.padding(horizontal = 16.dp, vertical = 12.dp)
                        .testTag("message-actions-preview"),
            )
            if (actions?.react == true) {
                val chips = presentation?.reactions.orEmpty()
                val quick = remember(scope) { scope.quickReactions(QUICK_REACTIONS) }
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    LazyRow(
                        Modifier.weight(1f),
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        items(quick, key = { it.key() }) { emoji ->
                            val mine = chips.any { it.emoji == emoji && it.mine }
                            IconButton(
                                onClick = {
                                    scope.work.launch {
                                        scope.setReaction(channelId, message.id, emoji, !mine)
                                    }
                                    onDismiss()
                                },
                                modifier =
                                    Modifier.semantics {
                                        contentDescription =
                                            ui(R.string.react_with_1_s, emoji.token(scope))
                                    },
                            ) {
                                ReactionEmojiGlyph(emoji, 28)
                            }
                        }
                    }
                    IconButton(onClick = { finish(MessageSheetResult.MoreReactions(message.id)) }) {
                        Icon(Icons.Outlined.AddReaction, ui(R.string.more_reactions))
                    }
                }
            }
            if (actions?.reply == true)
                SheetAction(ui(R.string.reply), Icons.AutoMirrored.Outlined.Reply) {
                    finish(MessageSheetResult.Reply(message.id))
                }
            if (actions?.edit == true)
                SheetAction(
                    ui(if (cardIndex == null) R.string.edit_message else R.string.edit_embed),
                    Icons.Outlined.Edit,
                ) {
                    finish(
                        if (cardIndex == null) MessageSheetResult.Edit(message)
                        else MessageSheetResult.EditEmbeds(message, cardIndex)
                    )
                }
            when (val pin = actions?.pin) {
                FfiPinChange.PIN,
                FfiPinChange.UNPIN -> PinAction(scope, channelId, message.id, pin, onDismiss)
                else -> {}
            }
            if (actions?.viewReactions == true && message.reactions.isNotEmpty())
                SheetAction(ui(R.string.reactions), Icons.Outlined.SentimentSatisfiedAlt) {
                    finish(MessageSheetResult.Reactions(message))
                }
            if (message.source.isNotBlank())
                SheetAction(ui(R.string.copy_text), Icons.Outlined.ContentCopy) {
                    clipboard.setText(AnnotatedString(message.source))
                    onDismiss()
                }
            MessageLinks(message)
            val deleteAs = actions?.delete
            if (deleteAs != null && deleteAs != FfiDeleteAs.UNSUPPORTED)
                SheetAction(ui(R.string.delete_message), Icons.Outlined.DeleteOutline) {
                    finish(MessageSheetResult.Delete(message, deleteAs))
                }
            val operation = message.operationId
            if (
                operation != null &&
                    (message.operationDelivery == Delivery.Failed ||
                        message.operationDelivery == Delivery.Unknown)
            ) {
                SheetAction(ui(R.string.retry_sending), Icons.Outlined.Refresh) {
                    finish(MessageSheetResult.Retry(message))
                }
                SheetAction(ui(R.string.discard_unsent_message), Icons.Outlined.DeleteOutline) {
                    coroutines.launch {
                        runCatching { scope.session.outgoing().discard(operation) }
                    }
                    onDismiss()
                }
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}

/** The sheet's quick reactions, as before. */
private const val QUICK_REACTIONS = 5

/** A reaction as text: the glyph, or a custom emoji's :name:. */
internal fun FfiReactionEmoji.token(scope: AccountScope): String =
    when (this) {
        is FfiReactionEmoji.Custom -> scope.emojis[emojiId]?.let { ":${it.name}:" } ?: ":?:"
        is FfiReactionEmoji.Unicode -> glyph
    }

@Composable
internal fun ReactionEmojiGlyph(emoji: FfiReactionEmoji, size: Int) {
    when (emoji) {
        is FfiReactionEmoji.Custom -> CustomEmojiGlyph(emoji.emojiId, ":?:", size)
        is FfiReactionEmoji.Unicode -> Text(emoji.glyph, fontSize = (size * 0.8f).sp)
    }
}

/** Pin or unpin, as the SDK allows; it shows its own progress and failure. */
@Composable
internal fun PinAction(
    scope: AccountScope,
    channelId: String,
    messageId: String,
    change: FfiPinChange,
    onDone: () -> Unit,
) {
    val coroutines = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    val pin = change == FfiPinChange.PIN
    ListItem(
        headlineContent = {
            Text(if (pin) ui(R.string.pin_message) else ui(R.string.unpin_message))
        },
        leadingContent = { Icon(Icons.Outlined.PushPin, null) },
        trailingContent =
            if (busy) {
                { CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp) }
            } else null,
        supportingContent =
            if (error.isNotBlank()) {
                { Text(error, color = MaterialTheme.colorScheme.error) }
            } else null,
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier =
            Modifier.clip(RoundedCornerShape(16.dp)).clickable(enabled = !busy) {
                busy = true
                error = ""
                coroutines.launch {
                    try {
                        val operations = scope.session.operations()
                        if (pin) operations.pinMessage(channelId, messageId)
                        else operations.unpinMessage(channelId, messageId)
                        onDone()
                    } catch (cancellation: CancellationException) {
                        throw cancellation
                    } catch (_: Exception) {
                        error = ui(R.string.couldn_t_update_this_pin_try_again)
                    } finally {
                        busy = false
                    }
                }
            },
    )
}

/** The message's links, each with Copy, as before. */
@Composable
internal fun MessageLinks(message: MessageItem) {
    val clipboard = LocalClipboardManager.current
    val links =
        remember(message.blocks) { message.blocks.links().filter(::isPublicLink).distinct() }
    var copied by remember(message.id) { mutableStateOf("") }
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
            supportingContent =
                if (copied == url) {
                    { Text(ui(R.string.copied_url)) }
                } else null,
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
            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        )
    }
}

/** Every link target in a message's content, in order. */
private fun List<FfiBlock>.links(): List<String> = buildList {
    fun inlines(parts: List<FfiInline>) {
        parts.forEach { part ->
            when (part) {
                is FfiInline.Text -> part.link?.let(::add)
                is FfiInline.Spoiler -> inlines(part.children)
                else -> {}
            }
        }
    }
    fun blocks(list: List<FfiBlock>) {
        list.forEach { block ->
            when (block) {
                is FfiBlock.Paragraph -> inlines(block.inlines)
                is FfiBlock.Heading -> inlines(block.inlines)
                is FfiBlock.Quote -> blocks(block.blocks)
                is FfiBlock.ListBlock -> block.items.forEach { blocks(it.blocks) }
                is FfiBlock.Table ->
                    (listOf(block.header) + block.rows).forEach { row ->
                        row.cells.forEach { inlines(it.inlines) }
                    }
                else -> {}
            }
        }
    }
    blocks(this@links)
}

/**
 * Deleting asks first. The author's own delete is queued durably by the SDK (it completes even if
 * the app closes); a moderator's waits for the server and shows a failure here.
 */
@Composable
internal fun DeleteMessageDialog(
    scope: AccountScope,
    channelId: String,
    message: MessageItem,
    by: FfiDeleteAs,
    onDismiss: () -> Unit,
) {
    val coroutines = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        title = { Text(ui(R.string.delete_this_message)) },
        text = {
            Text(
                if (error) ui(R.string.delete_message_failed)
                else ui(R.string.this_removes_the_message_for_everyone_you_can_t_undo_it),
                color =
                    if (error) MaterialTheme.colorScheme.error
                    else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        },
        confirmButton = {
            TextButton(
                enabled = !busy,
                onClick = {
                    busy = true
                    error = false
                    coroutines.launch {
                        try {
                            if (by == FfiDeleteAs.MODERATOR)
                                scope.session
                                    .operations()
                                    .moderateDeleteMessage(channelId, message.id)
                            else
                                scope.session
                                    .outgoing()
                                    .enqueue(
                                        channelId,
                                        UUID.randomUUID().toString(),
                                        FfiOperationKind.Delete(
                                            FfiMessageTarget.Remote(message.id)
                                        ),
                                        nowMicros(),
                                    )
                            onDismiss()
                        } catch (cancellation: CancellationException) {
                            throw cancellation
                        } catch (_: Exception) {
                            error = true
                        } finally {
                            busy = false
                        }
                    }
                },
            ) {
                Text(ui(R.string.delete), color = MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = {
            TextButton(enabled = !busy, onClick = onDismiss) { Text(ui(R.string.cancel)) }
        },
    )
}

/**
 * Sending again asks first. A send that definitely failed is retried as it is; one whose outcome is
 * unknown may already have arrived, so the person accepts a possible duplicate.
 */
@Composable
internal fun RetrySendingDialog(scope: AccountScope, message: MessageItem, onDismiss: () -> Unit) {
    val operation = message.operationId ?: return
    val unknown = message.operationDelivery == Delivery.Unknown
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(ui(R.string.retry_sending_2)) },
        text = {
            Text(
                if (unknown) ui(R.string.message_retry_confirmation)
                else ui(R.string.try_sending_this_message_again)
            )
        },
        confirmButton = {
            TextButton(
                onClick = {
                    val decision =
                        if (unknown) FfiRetryDecision.ACCEPT_POSSIBLE_DUPLICATE
                        else FfiRetryDecision.DEFINITE_FAILURE
                    scope.work.launch {
                        runCatching { scope.session.outgoing().retry(operation, decision) }
                    }
                    onDismiss()
                }
            ) {
                Text(ui(R.string.retry))
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(ui(R.string.cancel)) } },
    )
}
