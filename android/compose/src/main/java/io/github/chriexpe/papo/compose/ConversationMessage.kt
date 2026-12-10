@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.ExperimentalFoundationApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.papo.sdk.generated.FfiAvatarOwner
import java.text.SimpleDateFormat
import java.util.Date

@Composable
internal fun MessageRow(
    message: MessageItem,
    grouped: Boolean,
    afterMedia: Boolean = false,
    canReply: Boolean,
    onReply: () -> Unit,
    highlight: Boolean,
    joinPrevious: Boolean = false,
    joinNext: Boolean = false,
    onMention: (String) -> Unit,
    onJump: (String) -> Unit,
    onActions: () -> Unit,
    onReaction: (MessageReaction) -> Unit,
    onReactionPeople: (MessageReaction) -> Unit,
    media: @Composable () -> Unit,
    showCompactTime: Boolean = true,
) {
    val appearance = LocalClientPreferences.current
    val messageAppearance = LocalMessageAppearance.current
    val extraCompact = messageAppearance.extraCompact
    val headingHeight =
        maxOf(
            24.dp,
            48.dp -
                with(androidx.compose.ui.platform.LocalDensity.current) {
                    messageAppearance.lineHeight.toDp()
                } -
                messageAppearance.headingGap,
        )
    val openProfile = LocalOpenProfile.current
    val openExternal = LocalOpenExternalProfile.current
    val external = message.external
    val author = message.authorName()
    val person = if (external == null) LocalAccountScope.current?.member(message.authorId) else null
    val authorAction =
        Modifier.combinedClickable(
            onClickLabel = ui(R.string.open_1_s_profile, author),
            onLongClickLabel = ui(R.string.mention_named, author),
            onClick = {
                if (external != null) openExternal(external) else openProfile(message.authorId)
            },
            onLongClick = {
                if (external != null) openExternal(external) else person?.let { onMention(it.id) }
            },
        )
    val time =
        remember(message.atMillis, AppLanguage.locale) {
            SimpleDateFormat("HH:mm", AppLanguage.locale).format(Date(message.atMillis))
        }
    val highlightColor =
        when (message.highlightKind) {
            "direct" -> appearance.highlightColor("highlight-direct", "#E7A147")
            // The SDK reports a mention of everyone, not which role was mentioned, so the
            // role's own colour is not known here.
            "role" -> appearance.highlightColor("highlight-role", "#A78BFA")
            "reply" -> appearance.highlightColor("highlight-reply", "#65A8ED")
            else -> Color.Transparent
        }
    val hasHighlight = message.highlightKind.isNotEmpty() && !message.mine
    val spotlight by
        animateColorAsState(
            if (highlight) MaterialTheme.colorScheme.primary.copy(alpha = .14f)
            else if (hasHighlight) highlightColor.copy(alpha = .18f) else Color.Transparent,
            animationSpec = tween(250),
            label = ui(R.string.original_message_highlight),
        )
    val topRadius = if (hasHighlight && joinPrevious) 0.dp else 18.dp
    val bottomRadius = if (hasHighlight && joinNext) 0.dp else 18.dp
    SwipeToReply(message.id, canReply && !message.pending, onReply) {
        Row(
            Modifier.fillMaxWidth()
                .padding(horizontal = 8.dp)
                .testTag("message-${message.id}")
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
                    if (hasHighlight && !highlight)
                        drawRect(
                            highlightColor,
                            topLeft = Offset.Zero,
                            size = Size(3.dp.toPx(), size.height),
                        )
                }
                .semantics {
                    if (highlight) stateDescription = ui(R.string.original_message)
                    else if (hasHighlight) stateDescription = ui(R.string.message_mentions_you)
                    else if (grouped)
                        stateDescription =
                            ui(R.string.continued_message_from_1_s_at_2_s, author, time)
                    if (canReply && !message.pending)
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
                    start = if (extraCompact) 0.dp else 12.dp,
                    end = if (extraCompact) 0.dp else 12.dp,
                    // Put all separation before a message. Padding both sides made the first
                    // continuation inherit the author row's larger bottom padding.
                    top =
                        if (!grouped) messageAppearance.authorGap
                        else if (afterMedia)
                            maxOf(
                                messageAppearance.continuationGap,
                                messageAppearance.contentGap,
                            )
                        else messageAppearance.continuationGap,
                ),
            horizontalArrangement = Arrangement.spacedBy(if (extraCompact) 6.dp else 12.dp),
        ) {
            if (extraCompact && appearance.timestamps)
                CompactMessageTime(time, showCompactTime, message.replyTo != null, message.id)
            if (appearance.avatars && !extraCompact) {
                if (grouped) Spacer(Modifier.width(48.dp))
                else if (external != null || message.avatar is FfiAvatarOwner.Webhook)
                    WebhookAvatar(
                        message,
                        Modifier.size(48.dp)
                            .then(authorAction)
                            .padding(LocalUiDimensions.current.avatarInset),
                    )
                else
                    UserAvatar(
                        message.authorId,
                        author,
                        Modifier.size(48.dp)
                            .then(authorAction)
                            .padding(LocalUiDimensions.current.avatarInset),
                    )
            }
            Column(
                Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(messageAppearance.headingGap),
            ) {
                if (!extraCompact && !grouped)
                    MessageAuthorHeading(
                        message,
                        time,
                        external != null,
                        authorAction,
                        headingHeight,
                        appearance.timestamps,
                        onActions,
                    )
                val replyTo = message.replyTo
                if (replyTo != null && extraCompact)
                    CompactReplyPreview(message) { onJump(replyTo) }
                if (replyTo != null && !extraCompact)
                    Row(
                        Modifier.testTag("reply-preview-${message.id}")
                            .clip(RoundedCornerShape(8.dp))
                            .clickable(
                                role = Role.Button,
                                onClickLabel = ui(R.string.open_original_message),
                            ) {
                                onJump(replyTo)
                            }
                            .background(MaterialTheme.colorScheme.surfaceContainer)
                            .padding(8.dp),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Icon(
                            Icons.Outlined.Reply,
                            null,
                            Modifier.size(16.dp),
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Text(
                            message.replyText.ifBlank { ui(R.string.reply_to_an_earlier_message) },
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                if (message.pinned)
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
                if (extraCompact && !messageAppearance.inlineAuthor && !grouped)
                    MarkdownPrefix(compactAuthorPrefix(message))
                MessageContent(
                    message,
                    onActions,
                    prefix =
                        if (messageAppearance.inlineAuthor && !grouped) compactAuthorPrefix(message)
                        else null,
                    media = media,
                )
                if ((grouped || extraCompact) && message.edited)
                    Text(
                        if (appearance.timestamps) "${ui(R.string.edited)} · $time"
                        else ui(R.string.edited),
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                if (message.reactions.isNotEmpty())
                    MessageReactions(message.reactions, onReaction, onReactionPeople)
                if (message.pending)
                    Text(
                        when (message.delivery) {
                            Delivery.Unknown -> ui(R.string.delivery_unconfirmed_tap_to_retry)
                            Delivery.Failed -> ui(R.string.not_sent_tap_to_retry)
                            Delivery.Sending -> ui(R.string.sending)
                            else -> ui(R.string.queued_saved_on_this_device)
                        },
                        style = MaterialTheme.typography.labelSmall,
                        color =
                            if (
                                message.delivery == Delivery.Failed ||
                                    message.delivery == Delivery.Unknown
                            )
                                MaterialTheme.colorScheme.error
                            else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
            }
        }
    }
}

@Composable
private fun MessageAuthorHeading(
    message: MessageItem,
    time: String,
    external: Boolean,
    authorAction: Modifier,
    headingHeight: androidx.compose.ui.unit.Dp,
    timestamps: Boolean,
    onActions: () -> Unit,
) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            message.authorName(),
            color =
                if (!external) userNameColor(message.authorId)
                else MaterialTheme.colorScheme.onSurface,
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier =
                Modifier.weight(1f, fill = false)
                    // The heading absorbs any extra avatar height at small text sizes;
                    // the first continuation must have the same gap as later ones.
                    .heightIn(min = headingHeight)
                    .then(authorAction)
                    .wrapContentHeight(Alignment.CenterVertically)
                    .testTag("author-${message.id}"),
        )
        if (external) AppBadge()
        if (timestamps)
            Text(
                time,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        if (message.edited)
            Text(
                ui(R.string.edited),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        CompositionLocalProvider(LocalMinimumInteractiveComponentSize provides 0.dp) {
            IconButton(
                onClick = onActions,
                modifier = Modifier.size(headingHeight),
            ) {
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

@Composable
private fun MessageReactions(
    reactions: List<MessageReaction>,
    onReaction: (MessageReaction) -> Unit,
    onReactionPeople: (MessageReaction) -> Unit,
) {
    val scope = LocalAccountScope.current
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        reactions.forEach { reaction ->
            val custom = reaction.emojiId
            val name =
                if (custom != null) scope?.customEmoji(custom)?.name ?: ui(R.string.server_sticker)
                else reaction.unicode.orEmpty()
            Surface(
                shape = RoundedCornerShape(16.dp),
                color =
                    if (reaction.mine) MaterialTheme.colorScheme.primaryContainer
                    else if (MaterialTheme.colorScheme.surface.luminance() < .5f) Color(0xFF2E2E32)
                    else Color(0xFFECECEF),
                modifier =
                    Modifier.padding(vertical = 4.dp)
                        .clip(RoundedCornerShape(16.dp))
                        .combinedClickable(
                            onClick = { onReaction(reaction) },
                            onLongClick = { onReactionPeople(reaction) },
                            onLongClickLabel = ui(R.string.see_who_reacted),
                            role = Role.Button,
                        )
                        .semantics {
                            contentDescription = ui(R.string.reaction_named, name)
                            stateDescription =
                                if (reaction.mine)
                                    ui(
                                        R.string.you_reacted_count,
                                        uiQuantity(
                                            R.plurals.reaction_count,
                                            reaction.count.toInt(),
                                        ),
                                    )
                                else uiQuantity(R.plurals.reaction_count, reaction.count.toInt())
                        },
            ) {
                Row(
                    Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (custom != null) CustomEmojiGlyph(custom, ":$name:", 22)
                    else Text(reaction.unicode.orEmpty(), fontSize = 22.sp, maxLines = 1)
                    Text(" ${reaction.count}")
                }
            }
        }
    }
}

/** A webhook's or relayed author's picture, from the shown account's SDK media. */
@Composable
internal fun WebhookAvatar(message: MessageItem, modifier: Modifier) {
    val webhook = (message.avatar as? FfiAvatarOwner.Webhook)?.webhookId
    val author = message.authorName()
    val image = webhook?.let { LocalAccountScope.current?.webhookAvatar(it) }
    val context = androidx.compose.ui.platform.LocalContext.current
    var loaded by remember(image) { mutableStateOf(false) }
    Box(
        modifier.size(40.dp).clip(CircleShape).semantics {
            contentDescription = ui(R.string.member_avatar, author)
            stateDescription = if (loaded) ui(R.string.avatar_loaded) else uiLabel("Initials")
        }
    ) {
        if (!loaded) Avatar(author, Modifier.fillMaxSize())
        if (image != null)
            ManagedAsyncImage(
                image,
                null,
                MediaImages.loader(context),
                Modifier.fillMaxSize(),
                androidx.compose.ui.layout.ContentScale.Crop,
                onSuccess = { loaded = true },
                onError = { loaded = false },
                retentionKey = "webhook/${image.identity}",
                eager = true,
            )
    }
}

/** Chat, search and pins share the complete message body and media renderer. */
@Composable
internal fun MessageContent(
    message: MessageItem,
    onActions: () -> Unit,
    prefix: MessageTextPrefix? = null,
    media: @Composable () -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(LocalMessageAppearance.current.contentGap)) {
        // The SDK hides text that only repeats the message's own media link (for example a GIF).
        if (!message.hidesText && message.blocks.isNotEmpty())
            MessageText(message.blocks, onActions, prefix)
        else if (prefix != null) MarkdownPrefix(prefix)
        media()
    }
}
