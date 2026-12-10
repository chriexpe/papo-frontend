@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*

/**
 * Native message layout over immutable SDK rows. It owns no history, permissions or pending state.
 */
@Composable
internal fun SdkMessageRow(
    session: FfiSession,
    message: FfiMessage,
    content: FfiContent,
    members: List<FfiMemberItem>,
    reply: FfiReplyOriginal? = null,
    presentation: FfiMessagePresentation? = null,
    grouped: Boolean = false,
    afterMedia: Boolean = false,
    highlight: Boolean = false,
    joinPrevious: Boolean = false,
    joinNext: Boolean = false,
    pinned: Boolean? = null,
    showCompactTime: Boolean = true,
    onProfile: (String) -> Unit = {},
    onExternalProfile: (FfiExternalAuthor) -> Unit = {},
    onMention: (FfiMemberItem) -> Unit = {},
    onJump: (String) -> Unit = {},
    onReply: () -> Unit = {},
    onActions: () -> Unit = {},
    onReaction: (FfiReactionChip) -> Unit = {},
    onReactionPeople: (FfiReactionChip) -> Unit = {},
    onSticker: (String) -> Unit = {},
    onMedia: (SdkMessageMediaItem) -> Unit = {},
) {
    val view = remember(message) { message.snapshot() }
    val projection = remember(message, content) { message.directMedia(content) }
    DisposableEffect(projection) { onDispose { projection.content.close() } }
    val appearance = LocalClientPreferences.current
    val layout = LocalMessageAppearance.current
    val author = view.author
    val person =
        (author as? FfiAuthorIdentity.Person)?.let { who ->
            members.firstOrNull { it.id == who.userId }
        }
    val name =
        when (author) {
            is FfiAuthorIdentity.Person -> person?.displayName() ?: ui(R.string.unknown)
            is FfiAuthorIdentity.External ->
                author.author.name?.takeIf { it.isNotBlank() } ?: uiLabel("App")
            FfiAuthorIdentity.App -> uiLabel("App")
            FfiAuthorIdentity.Unavailable -> ui(R.string.unknown)
        }
    val isApp = author is FfiAuthorIdentity.External || author == FfiAuthorIdentity.App
    val colour = person?.nameColour?.color() ?: MaterialTheme.colorScheme.onSurface
    val openAuthor = {
        when (author) {
            is FfiAuthorIdentity.Person -> onProfile(author.userId)
            is FfiAuthorIdentity.External -> onExternalProfile(author.author)
            else -> Unit
        }
    }
    val authorAction =
        Modifier.combinedClickable(
            onClickLabel = ui(R.string.open_1_s_profile, name),
            onLongClickLabel = ui(R.string.mention_named, name),
            onClick = openAuthor,
            onLongClick = { if (person != null) onMention(person) else openAuthor() },
        )
    val time =
        remember(view.createdAt, AppLanguage.locale) {
            sdkMessageTime(view.createdAt, AppLanguage.locale)
        }
    val attention =
        remember(session, message, reply) {
            runCatching { session.messageAttention(message, reply) }.getOrNull()
        }
    val accent =
        when {
            attention?.mentionsYou == true ->
                appearance.highlightColor("highlight-direct", "#E7A147")
            attention?.mentionsEveryone == true ->
                appearance.highlightColor("highlight-role", "#A78BFA")
            attention?.repliesToYou == true ->
                appearance.highlightColor("highlight-reply", "#65A8ED")
            else -> Color.Transparent
        }
    val highlighted = accent != Color.Transparent
    val spotlight by
        animateColorAsState(
            if (highlight) MaterialTheme.colorScheme.primary.copy(alpha = .14f)
            else accent.copy(alpha = if (highlighted) .18f else 0f),
            tween(250),
            label = ui(R.string.original_message_highlight),
        )
    val canReply = presentation?.actions?.reply == true
    val id = view.id.orEmpty()
    val headingHeight =
        maxOf(
            24.dp,
            48.dp -
                with(androidx.compose.ui.platform.LocalDensity.current) {
                    layout.lineHeight.toDp()
                } -
                layout.headingGap,
        )
    SwipeToReply(id, canReply, onReply) {
        Row(
            Modifier.fillMaxWidth()
                .padding(horizontal = 8.dp)
                .testTag("message-$id")
                .background(
                    spotlight,
                    RoundedCornerShape(
                        topStart = if (highlighted && joinPrevious) 0.dp else 18.dp,
                        topEnd = if (highlighted && joinPrevious) 0.dp else 18.dp,
                        bottomStart = if (highlighted && joinNext) 0.dp else 18.dp,
                        bottomEnd = if (highlighted && joinNext) 0.dp else 18.dp,
                    ),
                )
                .drawBehind {
                    if (highlighted && !highlight)
                        drawRect(accent, Offset.Zero, Size(3.dp.toPx(), size.height))
                }
                .semantics {
                    if (highlight) stateDescription = ui(R.string.original_message)
                    else if (highlighted) stateDescription = ui(R.string.message_mentions_you)
                    else if (grouped)
                        stateDescription =
                            ui(R.string.continued_message_from_1_s_at_2_s, name, time)
                    if (canReply)
                        customActions =
                            listOf(
                                CustomAccessibilityAction(ui(R.string.reply)) {
                                    onReply()
                                    true
                                }
                            )
                }
                .combinedClickable(
                    onClick = {},
                    onLongClick = onActions,
                    onLongClickLabel = ui(R.string.message_actions),
                )
                .padding(
                    horizontal = if (layout.extraCompact) 0.dp else 12.dp,
                    vertical = 0.dp,
                )
                .padding(
                    top =
                        if (!grouped) layout.authorGap
                        else if (afterMedia) maxOf(layout.continuationGap, layout.contentGap)
                        else layout.continuationGap
                ),
            horizontalArrangement = Arrangement.spacedBy(if (layout.extraCompact) 6.dp else 12.dp),
        ) {
            if (layout.extraCompact && appearance.timestamps)
                CompactMessageTime(time, showCompactTime, view.replyTo != null, id)
            if (appearance.avatars && !layout.extraCompact) {
                if (grouped) Spacer(Modifier.width(48.dp))
                else
                    SdkMessageAvatar(
                        session,
                        view.avatar,
                        name,
                        Modifier.size(48.dp)
                            .then(authorAction)
                            .padding(LocalUiDimensions.current.avatarInset),
                    )
            }
            Column(
                Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(layout.headingGap),
            ) {
                if (!layout.extraCompact && !grouped)
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            name,
                            Modifier.weight(1f, fill = false)
                                .heightIn(min = headingHeight)
                                .then(authorAction)
                                .wrapContentHeight(Alignment.CenterVertically)
                                .testTag("author-$id"),
                            color = colour,
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        if (isApp) AppBadge()
                        if (appearance.timestamps)
                            Text(
                                time,
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        if (view.editedAt != null)
                            Text(
                                ui(R.string.edited),
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        IconButton(onClick = onActions, modifier = Modifier.size(headingHeight)) {
                            Icon(
                                Icons.Outlined.MoreHoriz,
                                ui(R.string.message_actions),
                                Modifier.size(18.dp),
                            )
                        }
                    }
                view.replyTo?.let { original ->
                    SdkReplyPreview(id, reply, members) { onJump(original) }
                }
                if (pinned == true)
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Icon(
                            Icons.Outlined.PushPin,
                            ui(R.string.pinned_message),
                            Modifier.size(14.dp),
                            tint = MaterialTheme.colorScheme.primary,
                        )
                        Text(
                            ui(R.string.pinned),
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.primary,
                        )
                    }
                val prefix =
                    if (layout.extraCompact && !grouped)
                        sdkAuthorPrefix(name, colour, isApp, openAuthor)
                    else null
                if (prefix != null && !layout.inlineAuthor) MarkdownPrefix(prefix)
                if (!view.hidesText)
                    MessageText(
                        projection.content,
                        session,
                        members,
                        prefix.takeIf { layout.inlineAuthor },
                        onProfile,
                        onSticker,
                    )
                SdkMessageMedia(session, message, projection.media, onMedia, onActions)
                if ((grouped || layout.extraCompact) && view.editedAt != null)
                    Text(
                        if (appearance.timestamps) "${ui(R.string.edited)} · $time"
                        else ui(R.string.edited),
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                presentation?.reactions?.let {
                    SdkMessageReactions(session, it, onReaction, onReactionPeople)
                }
            }
        }
    }
}
