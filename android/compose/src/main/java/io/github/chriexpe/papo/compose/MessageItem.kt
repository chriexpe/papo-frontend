package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Immutable
import com.papo.sdk.generated.FfiAuthorIdentity
import com.papo.sdk.generated.FfiAvatarOwner
import com.papo.sdk.generated.FfiBlock
import com.papo.sdk.generated.FfiContent
import com.papo.sdk.generated.FfiExternalAuthor
import com.papo.sdk.generated.FfiMentionTarget
import com.papo.sdk.generated.FfiMessage
import com.papo.sdk.generated.FfiMessageTarget
import com.papo.sdk.generated.FfiOperation
import com.papo.sdk.generated.FfiOperationKind
import com.papo.sdk.generated.FfiOperationState
import com.papo.sdk.generated.FfiReplyOriginal
import com.papo.sdk.generated.FfiSnippet
import com.papo.sdk.generated.FfiSnippetPart
import com.papo.sdk.generated.FfiTimelineItem
import com.papo.sdk.generated.parseMessageContent

/** Where a message of this account stands with the server, when it has not settled yet. */
internal enum class Delivery {
    Queued,
    Sending,
    Failed,
    Unknown,
}

/** One reaction on a message as its row shows it. */
@Immutable
internal data class MessageReaction(
    val emojiId: String?,
    val unicode: String?,
    val count: Long,
    val mine: Boolean,
)

/**
 * What one message row shows, made once per SDK row from its immutable payload. Rendering reads
 * only these plain values; the SDK handles ([message]) stay for media and actions.
 */
@Immutable
internal data class MessageItem(
    val id: String,
    val authorId: String,
    /** The name of an app or bridged author; a person's name is read when drawn. */
    val author: String,
    val personAuthor: Boolean,
    val external: FfiExternalAuthor?,
    val avatar: FfiAvatarOwner?,
    val atMillis: Long,
    val edited: Boolean,
    val blocks: List<FfiBlock>,
    val source: String,
    val hidesText: Boolean,
    val replyTo: String?,
    val replyAuthor: String?,
    val replyAuthorId: String?,
    val replyText: String,
    val pinned: Boolean,
    val mine: Boolean,
    val highlightKind: String,
    val reactions: List<MessageReaction>,
    /** Where this unsent message stands; null for a message the server has. */
    val delivery: Delivery?,
    /** The local id of the operation still pending on this message (its send, edit or delete). */
    val operationId: String?,
    /** Where that operation stands; null when none is pending. */
    val operationDelivery: Delivery?,
    val hasMedia: Boolean,
    val message: FfiMessage?,
) {
    val pending: Boolean
        get() = delivery != null
}

/**
 * The row for a chronological message. Author names come from the shown account's member list; the
 * highlight follows the SDK's attention facts: a mention of you, of everyone, or a reply to you.
 */
internal fun AccountScope.messageItem(row: FfiTimelineItem.Message): MessageItem =
    messageItem(row.id, row.message, row.content, row.reply, row.pending)

/**
 * A message outside a timeline (a pin, a search hit) as a row presents it; its content is parsed
 * here when the caller has none.
 */
internal fun AccountScope.standaloneItem(
    message: FfiMessage,
    content: FfiContent? = null,
): MessageItem? {
    val view = message.snapshot()
    val id = view.id ?: return null
    val parsed = content ?: parseMessageContent(view.content.orEmpty())
    return messageItem(id, message, parsed, null, null)
}

private fun AccountScope.messageItem(
    id: String,
    message: FfiMessage,
    content: FfiContent,
    reply: FfiReplyOriginal?,
    pending: FfiOperation?,
): MessageItem {
    val view = message.snapshot()
    val attention = session.messageAttention(message, reply)
    val pendingEdit = (pending?.kind as? FfiOperationKind.Edit)
    val blocks = pendingEdit?.let { parseMessageContent(it.content).blocks() } ?: content.blocks()
    val own = view.ownReactions.orEmpty()
    return MessageItem(
        id = id,
        authorId = (view.author as? FfiAuthorIdentity.Person)?.userId ?: view.authorId.orEmpty(),
        author = authorName(view.author),
        personAuthor = view.author is FfiAuthorIdentity.Person,
        external = (view.author as? FfiAuthorIdentity.External)?.author,
        avatar = view.avatar,
        atMillis = isoMillis(view.createdAt),
        edited = view.editedAt != null || pendingEdit != null,
        blocks = blocks,
        source = pendingEdit?.content ?: view.content.orEmpty(),
        hidesText = view.hidesText,
        replyTo = view.replyTo,
        replyAuthor = replyAuthor(reply),
        replyAuthorId = replyAuthorId(reply),
        replyText = replyText(reply),
        pinned = false,
        mine = view.authorId == account.userId,
        highlightKind =
            when {
                attention.mentionsYou -> "direct"
                attention.repliesToYou -> "reply"
                attention.mentionsEveryone -> "role"
                else -> ""
            },
        reactions =
            view.reactions.orEmpty().map { total ->
                MessageReaction(
                    total.emojiId,
                    total.unicode,
                    total.count ?: 0,
                    own.any { it.emojiId == total.emojiId && it.unicode == total.unicode },
                )
            },
        // The message itself is the server's; only its pending operation can still fail.
        delivery = null,
        operationId = pending?.id,
        operationDelivery = pending?.let { delivery(it.state) },
        hasMedia = !view.attachments.isNullOrEmpty() || !view.embeds.isNullOrEmpty(),
        message = message,
    )
}

/** A message of this account that history has not projected yet. */
internal fun AccountScope.echoItem(row: FfiTimelineItem.LocalEcho): MessageItem? {
    val outgoing = (row.operation.kind as? FfiOperationKind.Message)?.message ?: return null
    return MessageItem(
        id = row.id,
        authorId = account.userId,
        author = "",
        personAuthor = true,
        external = null,
        avatar = FfiAvatarOwner.User(account.userId),
        atMillis = row.operation.createdAtUs / 1_000,
        edited = false,
        blocks = parseMessageContent(outgoing.content).blocks(),
        source = outgoing.content,
        hidesText = false,
        replyTo = (outgoing.replyTo as? FfiMessageTarget.Remote)?.id,
        replyAuthor = replyAuthor(row.reply),
        replyAuthorId = replyAuthorId(row.reply),
        replyText = replyText(row.reply),
        pinned = false,
        mine = true,
        highlightKind = "",
        reactions = emptyList(),
        delivery = delivery(row.operation.state) ?: Delivery.Sending,
        operationId = row.operation.id,
        operationDelivery = delivery(row.operation.state) ?: Delivery.Sending,
        hasMedia = outgoing.attachments.isNotEmpty() || outgoing.gif != null,
        message = row.operation.message,
    )
}

private fun AccountScope.authorName(author: FfiAuthorIdentity): String =
    when (author) {
        is FfiAuthorIdentity.Person -> memberName(author.userId) ?: ui(R.string.someone)
        is FfiAuthorIdentity.External -> author.author.name ?: ui(R.string.someone)
        else -> ui(R.string.someone)
    }

private fun AccountScope.replyAuthor(reply: FfiReplyOriginal?): String? =
    (reply as? FfiReplyOriginal.Held)?.let { authorName(it.message.snapshot().author) }

private fun replyAuthorId(reply: FfiReplyOriginal?): String? =
    ((reply as? FfiReplyOriginal.Held)?.message?.snapshot()?.author as? FfiAuthorIdentity.Person)
        ?.userId

private fun AccountScope.replyText(reply: FfiReplyOriginal?): String =
    (reply as? FfiReplyOriginal.Held)?.let { snippetText(it.message.snippet(it.content)) }.orEmpty()

/** A one-line stand-in for a message, as the SDK summarized it. Spoilers stay hidden. */
internal fun AccountScope.snippetText(snippet: FfiSnippet): String =
    snippetLine(snippet, ::memberName)

/**
 * [snippet] as one line, a mentioned person named by [nameOf] (null when unknown: "Someone").
 * Spoilers stay hidden.
 */
internal fun snippetLine(snippet: FfiSnippet, nameOf: (String) -> String?): String =
    when (snippet) {
        is FfiSnippet.Text ->
            snippet.parts.joinToString("") { part ->
                when (part) {
                    is FfiSnippetPart.Text -> part.text
                    is FfiSnippetPart.Mention ->
                        when (val target = part.target) {
                            is FfiMentionTarget.User ->
                                "@" + (nameOf(target.userId) ?: ui(R.string.someone))
                            FfiMentionTarget.Everyone -> "@everyone"
                        }
                    is FfiSnippetPart.CustomEmoji -> part.raw
                    FfiSnippetPart.Spoiler -> "▒▒▒"
                }
            }
        FfiSnippet.Gif -> "GIF"
        FfiSnippet.Image -> uiLabel("Image")
        FfiSnippet.Video -> uiLabel("Video")
        FfiSnippet.Audio -> uiLabel("Audio")
        is FfiSnippet.File -> snippet.name
        is FfiSnippet.Link -> snippet.title ?: snippet.domain.orEmpty()
        FfiSnippet.Empty -> ""
    }

private fun delivery(state: FfiOperationState): Delivery? =
    when (state) {
        FfiOperationState.PREPARING,
        FfiOperationState.QUEUED -> Delivery.Queued
        FfiOperationState.SENDING -> Delivery.Sending
        FfiOperationState.FAILED -> Delivery.Failed
        FfiOperationState.UNKNOWN -> Delivery.Unknown
        else -> null
    }

/** Milliseconds of a backend timestamp; 0 when it cannot be read. */
internal fun isoMillis(value: String?): Long =
    value
        ?.let { runCatching { java.time.OffsetDateTime.parse(it).toInstant().toEpochMilli() } }
        ?.getOrNull() ?: 0L

/**
 * The name a row shows for its author, read when drawn so a member list that arrives later names
 * rows already on screen.
 */
@androidx.compose.runtime.Composable
internal fun MessageItem.authorName(): String =
    if (personAuthor) LocalAccountScope.current?.memberName(authorId) ?: ui(R.string.someone)
    else author

@androidx.compose.runtime.Composable
internal fun MessageItem.replyAuthorName(): String? =
    replyAuthorId?.let { LocalAccountScope.current?.memberName(it) } ?: replyAuthor
