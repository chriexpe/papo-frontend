@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.NotificationsOff
import androidx.compose.material.icons.outlined.VolumeUp
import androidx.compose.material3.Badge
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.papo.sdk.generated.FfiChannelItem
import com.papo.sdk.generated.FfiChannelKind
import com.papo.sdk.generated.FfiUnreadCount

/** Native row presentation; channel order, access and unread evidence belong to the SDK. */
@Composable
internal fun ChannelItem(
    channel: FfiChannelItem,
    onOpen: (String) -> Unit,
    onSettings: ((String) -> Unit)? = null,
    muted: Boolean = false,
) {
    ChannelRow(
        id = channel.id,
        name = channel.name.orEmpty(),
        topic = channel.topic.orEmpty(),
        voice = channel.kind == FfiChannelKind.VOICE,
        unread = channel.badges?.hasUnread == true,
        mentions = channel.badges?.mentionCount?.badgeLabel(),
        muted = muted,
        onOpen = { onOpen(channel.id) },
        onSettings = onSettings?.let { action -> { action(channel.id) } },
    )
}

/** Unknown coverage retains its plus sign; absent evidence never becomes a numeric zero. */
internal fun FfiUnreadCount.badgeLabel(): String? =
    when (this) {
        is FfiUnreadCount.Exact -> if (count > 0uL) count.toString() else null
        is FfiUnreadCount.AtLeast -> if (count > 0uL) "$count+" else null
    }

/** Shared visual layout for the migration's old caller and the SDK channel projection. */
@Composable
internal fun ChannelRow(
    id: String,
    name: String,
    topic: String,
    voice: Boolean,
    unread: Boolean,
    mentions: String?,
    muted: Boolean,
    onOpen: () -> Unit,
    onSettings: (() -> Unit)?,
) {
    DensityListItem(
        headlineContent = {
            Text(
                name,
                fontWeight = if (!muted && unread) FontWeight.Bold else FontWeight.Medium,
                color = MaterialTheme.colorScheme.onSurface.copy(alpha = if (muted) .55f else 1f),
            )
        },
        supportingContent =
            if (topic.isNotBlank()) {
                { Text(topic, maxLines = 1, overflow = TextOverflow.Ellipsis) }
            } else null,
        leadingContent = {
            Box(
                Modifier.size(LocalUiDimensions.current.listIcon)
                    .clip(RoundedCornerShape(14.dp))
                    .background(MaterialTheme.colorScheme.surfaceContainer),
                contentAlignment = Alignment.Center,
            ) {
                if (voice) {
                    Icon(
                        Icons.Outlined.VolumeUp,
                        ui(R.string.voice_channel),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                } else {
                    Text("#", fontSize = 23.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        },
        trailingContent = {
            when {
                muted -> Icon(Icons.Outlined.NotificationsOff, ui(R.string.channel_muted_state))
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
            Modifier.testTag("channel-$id")
                .clip(RoundedCornerShape(18.dp))
                .combinedClickable(
                    onClick = onOpen,
                    onLongClick = onSettings,
                    onLongClickLabel = ui(R.string.channel_settings),
                ),
    )
}
