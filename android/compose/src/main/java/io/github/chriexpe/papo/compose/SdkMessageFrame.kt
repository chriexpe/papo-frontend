@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.MoreHoriz
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiAvatarOwner

/** Original native row geometry, shared by received messages and the SDK's local echoes. */
@Composable
internal fun SdkMessageFrame(
    owner: SdkSessionOwner?,
    id: String,
    author: String,
    avatar: FfiAvatarOwner?,
    authorColor: Color,
    external: Boolean,
    time: String,
    edited: Boolean = false,
    grouped: Boolean = false,
    afterMedia: Boolean = false,
    highlight: Boolean = false,
    dimmed: Boolean = false,
    attentionColor: Color? = null,
    joinPrevious: Boolean = false,
    joinNext: Boolean = false,
    canReply: Boolean = false,
    onReply: () -> Unit = {},
    onAuthor: (() -> Unit)? = null,
    onMention: (() -> Unit)? = null,
    onActions: () -> Unit,
    onClick: () -> Unit = {},
    showCompactTime: Boolean = true,
    hasReply: Boolean = false,
    reply: @Composable () -> Unit = {},
    pinned: Boolean = false,
    content: @Composable (MessageTextPrefix?) -> Unit,
    afterContent: @Composable () -> Unit = {},
    avatarContent: @Composable ((Modifier) -> Unit)? = null,
) {
    require(owner != null || avatarContent != null) { "a row needs its owner or local avatar" }
    val appearance = LocalClientPreferences.current
    val messageAppearance = LocalMessageAppearance.current
    val continued = grouped && messageAppearance.grouped
    val extraCompact = messageAppearance.extraCompact
    val headingHeight =
        maxOf(
            24.dp,
            48.dp -
                with(LocalDensity.current) { messageAppearance.lineHeight.toDp() } -
                messageAppearance.headingGap,
        )
    val authorAction =
        if (onAuthor != null)
            Modifier.combinedClickable(
                onClickLabel = ui(R.string.open_1_s_profile, author),
                onLongClickLabel = ui(R.string.mention_named, author),
                onClick = onAuthor,
                onLongClick = onMention ?: onAuthor,
            )
        else Modifier
    val spotlight by
        animateColorAsState(
            if (highlight) MaterialTheme.colorScheme.primary.copy(alpha = .14f)
            else attentionColor?.copy(alpha = .18f) ?: Color.Transparent,
            animationSpec = tween(250),
            label = ui(R.string.original_message_highlight),
        )
    val topRadius = if (attentionColor != null && joinPrevious) 0.dp else 18.dp
    val bottomRadius = if (attentionColor != null && joinNext) 0.dp else 18.dp
    SwipeToReply(id, canReply, onReply) {
        Row(
            Modifier.fillMaxWidth()
                .alpha(if (dimmed) .5f else 1f)
                .padding(horizontal = 8.dp)
                .testTag("message-$id")
                .background(
                    spotlight,
                    RoundedCornerShape(
                        topStart = topRadius,
                        topEnd = topRadius,
                        bottomStart = bottomRadius,
                        bottomEnd = bottomRadius,
                    ),
                )
                .drawBehind {
                    if (attentionColor != null && !highlight)
                        drawRect(
                            attentionColor,
                            topLeft = Offset.Zero,
                            size = Size(3.dp.toPx(), size.height),
                        )
                }
                .semantics {
                    if (highlight) stateDescription = ui(R.string.original_message)
                    else if (attentionColor != null)
                        stateDescription = ui(R.string.message_mentions_you)
                    else if (continued)
                        stateDescription =
                            ui(R.string.continued_message_from_1_s_at_2_s, author, time)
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
                    onClick = onClick,
                    onLongClick = onActions,
                    onLongClickLabel = ui(R.string.message_actions),
                )
                .padding(
                    start = if (extraCompact) 0.dp else 12.dp,
                    end = if (extraCompact) 0.dp else 12.dp,
                    top =
                        if (!continued) messageAppearance.authorGap
                        else if (afterMedia)
                            maxOf(messageAppearance.continuationGap, messageAppearance.contentGap)
                        else messageAppearance.continuationGap,
                ),
            horizontalArrangement = Arrangement.spacedBy(if (extraCompact) 6.dp else 12.dp),
        ) {
            if (extraCompact && appearance.timestamps)
                CompactMessageTime(time, showCompactTime, hasReply, id)
            if (appearance.avatars && !extraCompact) {
                if (continued) Spacer(Modifier.width(48.dp))
                else {
                    val avatarModifier =
                        Modifier.size(48.dp)
                            .then(authorAction)
                            .padding(LocalUiDimensions.current.avatarInset)
                    if (avatarContent != null) avatarContent(avatarModifier)
                    else if (owner != null) SdkAvatar(owner, avatar, author, avatarModifier)
                }
            }
            Column(
                Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(messageAppearance.headingGap),
            ) {
                if (!extraCompact && !continued)
                    SdkMessageHeading(
                        id,
                        author,
                        authorColor,
                        external,
                        time,
                        edited,
                        authorAction,
                        headingHeight,
                        appearance.timestamps,
                        onActions,
                    )
                if (hasReply) reply()
                if (pinned)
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
                    if (!continued && (extraCompact || messageAppearance.inlineAuthor))
                        sdkCompactAuthorPrefix(id, author, external, authorColor, onAuthor)
                    else null
                if (extraCompact && !messageAppearance.inlineAuthor && prefix != null)
                    MarkdownPrefix(prefix)
                content(prefix.takeIf { messageAppearance.inlineAuthor })
                if ((continued || extraCompact) && edited)
                    Text(
                        if (appearance.timestamps) "${ui(R.string.edited)} · $time"
                        else ui(R.string.edited),
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                afterContent()
            }
        }
    }
}

@Composable
private fun SdkMessageHeading(
    id: String,
    author: String,
    color: Color,
    external: Boolean,
    time: String,
    edited: Boolean,
    authorAction: Modifier,
    headingHeight: Dp,
    timestamps: Boolean,
    onActions: () -> Unit,
) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            author,
            color = color,
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier =
                Modifier.weight(1f, fill = false)
                    .heightIn(min = headingHeight)
                    .then(authorAction)
                    .wrapContentHeight(Alignment.CenterVertically)
                    .testTag("author-$id"),
        )
        if (external) AppBadge()
        if (timestamps)
            Text(
                time,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        if (edited)
            Text(
                ui(R.string.edited),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        CompositionLocalProvider(LocalMinimumInteractiveComponentSize provides 0.dp) {
            IconButton(onClick = onActions, modifier = Modifier.size(headingHeight)) {
                Icon(
                    Icons.Outlined.MoreHoriz,
                    ui(R.string.message_actions),
                    Modifier.size(18.dp),
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}
