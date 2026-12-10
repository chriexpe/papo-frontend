package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import com.papo.sdk.generated.*
import java.text.SimpleDateFormat
import java.time.Instant
import java.time.ZoneId
import java.util.Date
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Exact shared row payload and policy facts inside the original native message presentation. */
@Composable
internal fun SdkMessageRow(
    session: FfiSession,
    item: FfiTimelineItem.Message,
    previous: FfiTimelineItem.Message?,
    next: FfiTimelineItem.Message?,
    highlight: Boolean,
    members: List<FfiMemberItem>,
    outgoingRevision: ULong,
    capabilities: FfiChannelCapabilitiesState,
    pinned: Boolean? = null,
    observeSource: suspend () -> FfiSourceMessageSubscription,
    onProfile: (String) -> Unit,
    onExternal: (FfiExternalAuthor, FfiAvatarOwner?) -> Unit,
    onSticker: (String) -> Unit,
    onReply: (FfiMessage) -> Unit,
    onMention: (String) -> Unit,
    onJump: (FfiTimelineOpen) -> Unit,
    onActions: (FfiMessage) -> Unit,
    onReaction: (FfiMessage, FfiReactionChip) -> Unit,
    onReactionPeople: (FfiMessage, FfiReactionChip) -> Unit,
    onEmbedActions: ((FfiMessage, String) -> Unit)? = null,
) {
    val owner = requireSdkMediaOwner(session)
    val scope = rememberSdkSurfaceScope(owner)
    val view = remember(item.message) { item.message.snapshot() }
    val before = remember(previous?.message) { previous?.message?.snapshot() }
    val after = remember(next?.message) { next?.message?.snapshot() }
    val catalog by rememberSdkEmojiCatalog(owner)
    val edit = item.pending?.kind as? FfiOperationKind.Edit
    val editedContent =
        remember(edit?.content, catalog) {
            edit?.let { catalog?.parse(it.content) ?: parseMessageContent(it.content) }
        }
    DisposableEffect(editedContent) { onDispose { editedContent?.close() } }
    var presentation by
        remember(owner, item.message) { mutableStateOf<FfiMessagePresentation?>(null) }
    var attention by remember(owner, item.message) { mutableStateOf<FfiMessageAttention?>(null) }
    var previousAttention by
        remember(owner, previous?.message) { mutableStateOf<FfiMessageAttention?>(null) }
    var nextAttention by
        remember(owner, next?.message) { mutableStateOf<FfiMessageAttention?>(null) }
    DisposableEffect(scope, item, previous, next, outgoingRevision, capabilities, pinned) {
        val job = scope.launch {
            presentation = null
            try {
                attention = session.messageAttention(item.message, item.reply)
                previousAttention = previous?.let { session.messageAttention(it.message, it.reply) }
                nextAttention = next?.let { session.messageAttention(it.message, it.reply) }
                presentation = session.messagePresentation(item.message, pinned)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                // No stale capability enables a gesture after shared policy becomes unavailable.
                presentation = null
                attention = null
                previousAttention = null
                nextAttention = null
            }
        }
        onDispose { job.cancel() }
    }
    val author = sdkAuthorName(view.author, members)
    val person = (view.author as? FfiAuthorIdentity.Person)?.userId
    val external = (view.author as? FfiAuthorIdentity.External)?.author
    val authorClick: (() -> Unit)? =
        when {
            external != null -> ({ onExternal(external, view.avatar) })
            person != null -> ({ onProfile(person) })
            else -> null
        }
    val color =
        members.firstOrNull { it.id == person }?.nameColour?.color()
            ?: MaterialTheme.colorScheme.onSurface
    val at = remember(view.createdAt) { sdkMessageTime(view.createdAt) }
    val beforeAt = remember(before?.createdAt) { sdkMessageTime(before?.createdAt) }
    val grouped = remember(view, before) { sdkMessagesGroup(before, view) }
    val attentionKind = attention.nativeHighlight()
    val attentionColor =
        when (attentionKind) {
            1 -> LocalClientPreferences.current.highlightColor("highlight-direct", "#E7A147")
            2 -> LocalClientPreferences.current.highlightColor("highlight-role", "#A78BFA")
            3 -> LocalClientPreferences.current.highlightColor("highlight-reply", "#65A8ED")
            else -> null
        }
    val openMedia = LocalOpenSdkMedia.current
    val actions = { onActions(item.message) }
    SdkMessageFrame(
        owner = owner,
        id = item.id,
        author = author,
        avatar = view.avatar,
        authorColor = color,
        external =
            view.author is FfiAuthorIdentity.External || view.author == FfiAuthorIdentity.App,
        time = sdkDisplayTime(at),
        edited = !view.editedAt.isNullOrBlank(),
        dimmed =
            item.pending?.kind is FfiOperationKind.Delete &&
                item.pending?.state in
                    setOf(
                        FfiOperationState.PREPARING,
                        FfiOperationState.QUEUED,
                        FfiOperationState.SENDING,
                        FfiOperationState.SENT,
                    ),
        grouped = grouped,
        afterMedia =
            before?.let { !it.attachments.isNullOrEmpty() || !it.embeds.isNullOrEmpty() } == true,
        highlight = highlight,
        attentionColor = attentionColor,
        joinPrevious =
            before != null &&
                attentionKind != 0 &&
                attentionKind == previousAttention.nativeHighlight(),
        joinNext =
            after != null && attentionKind != 0 && attentionKind == nextAttention.nativeHighlight(),
        canReply = presentation?.actions?.reply == true,
        onReply = { onReply(item.message) },
        onAuthor = authorClick,
        onMention = person?.let { { onMention(it) } } ?: authorClick,
        onActions = actions,
        showCompactTime = at == null || beforeAt == null || at / 60_000 != beforeAt / 60_000,
        hasReply = item.reply != null || !view.replyTo.isNullOrBlank(),
        reply = { SdkMessageReply(item.id, item.reply, view.replyTo, members, onJump) },
        pinned = pinned == true,
        content = { prefix ->
            Column(
                verticalArrangement =
                    Arrangement.spacedBy(LocalMessageAppearance.current.contentGap)
            ) {
                if (!view.hidesText)
                    MessageText(
                        editedContent ?: item.content,
                        session,
                        members,
                        prefix,
                        onProfile,
                        onSticker,
                    )
                else if (prefix != null) MarkdownPrefix(prefix)
                SdkMessageMedia(
                    owner,
                    item.message,
                    { openMedia(item.message, it, observeSource) },
                    actions,
                    onEmbedActions =
                        onEmbedActions
                            ?.takeIf { presentation?.actions?.edit == true }
                            ?.let { edit -> { embedId -> edit(item.message, embedId) } },
                )
            }
        },
        afterContent = {
            presentation?.let { facts ->
                SdkMessageReactions(
                    owner,
                    facts,
                    { onReaction(item.message, it) },
                    { onReactionPeople(item.message, it) },
                )
            }
            SdkPendingMessageChange(item.pending, actions)
        },
    )
}

/** Native colour precedence only; all mention and reply ownership comes from shared attention. */
private fun FfiMessageAttention?.nativeHighlight(): Int =
    when {
        this == null -> 0
        mentionsYou -> 1
        mentionsEveryone -> 2
        repliesToYou -> 3
        else -> 0
    }

internal fun sdkMessageTime(value: String?): Long? = value?.let {
    runCatching { Instant.parse(it).toEpochMilli() }.getOrNull()
}

@Composable
internal fun sdkDisplayTime(at: Long?): String =
    remember(at, AppLanguage.locale) {
        at?.let { SimpleDateFormat("HH:mm", AppLanguage.locale).format(Date(it)) }.orEmpty()
    }

/**
 * Grouping is native layout: identical display author, forward time under five minutes, one day.
 */
internal fun sdkMessagesGroup(previous: FfiMessageView?, current: FfiMessageView): Boolean {
    if (previous == null) return false
    val sameAuthor =
        when (val author = current.author) {
            is FfiAuthorIdentity.Person ->
                (previous.author as? FfiAuthorIdentity.Person)?.userId == author.userId
            is FfiAuthorIdentity.External -> {
                val before = (previous.author as? FfiAuthorIdentity.External)?.author
                !author.author.id.isNullOrBlank() &&
                    !author.author.source.isNullOrBlank() &&
                    before?.id == author.author.id &&
                    before?.source == author.author.source
            }
            FfiAuthorIdentity.App ->
                previous.author == FfiAuthorIdentity.App &&
                    !current.webhookId.isNullOrBlank() &&
                    previous.webhookId == current.webhookId
            FfiAuthorIdentity.Unavailable -> false
        }
    if (!sameAuthor) return false
    val first = sdkMessageTime(previous.createdAt) ?: return false
    val second = sdkMessageTime(current.createdAt) ?: return false
    if (second < first || second - first >= 300_000) return false
    val zone = ZoneId.systemDefault()
    return Instant.ofEpochMilli(first).atZone(zone).toLocalDate() ==
        Instant.ofEpochMilli(second).atZone(zone).toLocalDate()
}
