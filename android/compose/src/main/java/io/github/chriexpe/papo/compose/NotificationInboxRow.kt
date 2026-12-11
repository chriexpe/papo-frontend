@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.displayName
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

/**
 * One notification in the inbox, in the established look: the server, who wrote and where, the text
 * the server kept, when, and Read while unread. [scope] names people and places; a row whose
 * conversation this account no longer has can't be opened.
 */
@Composable
internal fun NotificationInboxRow(
    entry: InboxEntry,
    scope: AccountScope?,
    serverName: String,
    read: Boolean,
    reading: Boolean,
    onRead: () -> Unit,
    onOpen: (channelId: String, messageId: String) -> Unit,
) {
    val view = entry.view
    val channelId = view.channelId
    val messageId = view.messageId
    val channel = scope?.channels?.rows?.items?.firstOrNull { it.id == channelId }
    val direct = scope?.directs?.rows?.items?.firstOrNull { it.channelId == channelId }
    // The server is the row's top line; a direct message says so where a channel names itself.
    val place =
        channel?.name?.let { "#$it" }
            ?: direct?.let { ui(R.string.notification_direct_message) }
            ?: ""
    val author =
        view.externalAuthor?.name
            ?: view.authorId?.let { scope?.memberName(it) }
            ?: direct
                ?.takeIf { view.authorId == it.userId }
                ?.let { displayName(it.nickname, it.username) }
            ?: ""
    val canOpen = channelId != null && messageId != null && (channel != null || direct != null)
    val at = isoMillis(view.createdAt)
    ListItem(
        overlineContent = { Text(serverName, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        headlineContent = {
            Text(
                author.ifBlank { ui(R.string.message) } +
                    (if (place.isNotBlank()) " · $place" else ""),
                fontWeight = if (read) FontWeight.Normal else FontWeight.SemiBold,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        },
        supportingContent = {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(
                    view.messageContent.orEmpty().ifBlank { ui(R.string.new_message) },
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                )
                if (at > 0)
                    Text(
                        Instant.ofEpochMilli(at)
                            .atZone(ZoneId.systemDefault())
                            .format(
                                DateTimeFormatter.ofLocalizedDateTime(FormatStyle.SHORT)
                                    .withLocale(AppLanguage.locale)
                            ),
                        style = MaterialTheme.typography.labelSmall,
                    )
                if (!canOpen)
                    Text(
                        ui(R.string.conversation_unavailable),
                        style = MaterialTheme.typography.labelSmall,
                    )
            }
        },
        leadingContent = {
            val authorId = view.authorId
            if (authorId != null) UserAvatar(authorId, author)
            else Icon(Icons.Outlined.NotificationsNone, null)
        },
        trailingContent = {
            if (!read)
                IconButton(enabled = !reading, onClick = onRead) {
                    Icon(Icons.Outlined.Done, ui(R.string.mark_notification_as_read))
                }
            else Icon(Icons.Outlined.ChevronRight, null)
        },
        colors =
            ListItemDefaults.colors(
                containerColor =
                    if (read) MaterialTheme.colorScheme.surfaceContainerLow
                    else MaterialTheme.colorScheme.primaryContainer.copy(alpha = .4f)
            ),
        modifier =
            Modifier.testTag("notification-${entry.key}")
                .clip(RoundedCornerShape(20.dp))
                .semantics { stateDescription = if (read) uiLabel("Read") else ui(R.string.unread) }
                .clickable(
                    enabled = canOpen,
                    onClickLabel = ui(R.string.open_notification_message),
                ) {
                    if (channelId != null && messageId != null) onOpen(channelId, messageId)
                },
    )
}
