@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.papo.sdk.generated.*

/** Formats SDK evidence only; lower bounds retain the Desktop's existing `n+` presentation. */
internal fun sdkMentionLabel(count: FfiUnreadCount?): String? =
    when (count) {
        is FfiUnreadCount.Exact -> count.count.takeIf { it > 0uL }?.toString()
        is FfiUnreadCount.AtLeast -> count.count.takeIf { it > 0uL }?.let { "$it+" }
        null -> null
    }

@Composable
internal fun SdkChannelItem(
    channel: FfiChannelItem,
    muted: Boolean?,
    onOpen: () -> Unit,
    onSettings: () -> Unit,
) {
    NativeChannelRow(
        channel.name.orEmpty(),
        channel.topic,
        channel.kind == FfiChannelKind.VOICE,
        muted,
        sdkMentionLabel(channel.badges?.mentionCount),
        channel.badges?.hasUnread == true,
        onOpen,
        onSettings,
    )
}

/** Presentation fields only; live badges and permissions are still supplied by the SDK wrapper. */
@Composable
internal fun NativeChannelRow(
    name: String,
    topic: String?,
    voice: Boolean,
    muted: Boolean?,
    mentions: String?,
    unread: Boolean,
    onOpen: () -> Unit,
    onSettings: () -> Unit,
) {
    DensityListItem(
        headlineContent = {
            Text(
                name,
                fontWeight = if (muted != true && unread) FontWeight.Bold else FontWeight.Medium,
                color =
                    MaterialTheme.colorScheme.onSurface.copy(
                        alpha = if (muted == true) .55f else 1f
                    ),
            )
        },
        supportingContent =
            topic
                ?.takeIf { it.isNotBlank() }
                ?.let { topic ->
                    { Text(topic, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                },
        leadingContent = {
            Box(
                Modifier.size(LocalUiDimensions.current.listIcon)
                    .clip(RoundedCornerShape(14.dp))
                    .background(MaterialTheme.colorScheme.surfaceContainer),
                contentAlignment = Alignment.Center,
            ) {
                if (voice)
                    Icon(
                        Icons.Outlined.VolumeUp,
                        ui(R.string.voice_channel),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                else Text("#", fontSize = 23.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
        trailingContent = {
            when {
                muted == true ->
                    Icon(Icons.Outlined.NotificationsOff, ui(R.string.channel_muted_state))
                mentions != null -> Badge { Text(mentions) }
                unread ->
                    Box(
                        Modifier.size(8.dp)
                            .background(MaterialTheme.colorScheme.primary, CircleShape)
                    )
                else ->
                    Icon(
                        Icons.Outlined.ChevronRight,
                        null,
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
            }
        },
        modifier =
            Modifier.clip(RoundedCornerShape(18.dp))
                .combinedClickable(
                    onClick = onOpen,
                    onLongClick = onSettings,
                    onLongClickLabel = ui(R.string.channel_settings),
                ),
    )
}

@Composable
internal fun SdkDirectMessageItem(
    owner: SdkSessionOwner,
    item: FfiDirectMessageItem,
    badges: FfiChannelBadges?,
    slots: SdkChannelListSlots,
    nameColor: Color,
    onOpen: () -> Unit,
    onProfile: () -> Unit,
    onOptions: () -> Unit,
) {
    val name = displayName(item.nickname, item.username).orEmpty()
    SdkDirectRow(
        item,
        badges,
        nameColor,
        avatar = { slots.avatar(owner, item.userId, name, it, CircleShape) },
        onOpen = onOpen,
        onProfile = onProfile,
        onOptions = onOptions,
    )
}

/** Original local/global direct row differs only by its optional server caption. */
@Composable
internal fun SdkDirectRow(
    item: FfiDirectMessageItem,
    badges: FfiChannelBadges?,
    nameColor: Color,
    avatar: @Composable (Modifier) -> Unit,
    onOpen: () -> Unit,
    onProfile: () -> Unit,
    onOptions: () -> Unit,
    server: String? = null,
) {
    NativeDirectRow(
        displayName(item.nickname, item.username).orEmpty(),
        sdkMentionLabel(badges?.mentionCount),
        badges?.hasUnread == true,
        nameColor,
        avatar,
        onOpen,
        onProfile,
        onOptions,
        "dm-${item.account.serverId}-${item.channelId}",
        server,
    )
}

@Composable
internal fun NativeDirectRow(
    name: String,
    mentions: String?,
    unread: Boolean,
    nameColor: Color,
    avatar: @Composable (Modifier) -> Unit,
    onOpen: () -> Unit,
    onProfile: () -> Unit,
    onOptions: () -> Unit,
    tag: String,
    server: String? = null,
) {
    DensityListItem(
        headlineContent = {
            Text(
                name,
                color = nameColor,
                fontWeight = if (unread) FontWeight.SemiBold else FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        },
        supportingContent =
            server?.let { { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) } },
        leadingContent = {
            Box(
                Modifier.size(48.dp).clickable(onClick = onProfile),
                contentAlignment = Alignment.Center,
            ) {
                avatar(Modifier.size(LocalUiDimensions.current.listIcon))
            }
        },
        trailingContent = {
            when {
                mentions != null -> Badge { Text(mentions) }
                unread ->
                    Box(
                        Modifier.size(8.dp)
                            .background(MaterialTheme.colorScheme.primary, CircleShape)
                    )
                else -> Icon(Icons.Outlined.ChevronRight, null)
            }
        },
        modifier =
            Modifier.testTag(tag)
                .clip(RoundedCornerShape(18.dp))
                .combinedClickable(
                    onClick = onOpen,
                    onLongClick = onOptions,
                    onLongClickLabel = ui(R.string.conversation_options),
                ),
    )
}

@Composable
internal fun SdkSearchHeading(text: String) {
    Text(
        text,
        Modifier.padding(start = 20.dp, top = 20.dp, bottom = 8.dp),
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}
