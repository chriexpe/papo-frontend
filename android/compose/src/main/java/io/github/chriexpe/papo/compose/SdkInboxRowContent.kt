package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

/** The original inbox row geometry; the caller supplies already admitted shared display facts. */
@Composable
internal fun SdkInboxRowContent(
    key: String,
    server: String,
    author: String,
    channel: String,
    body: String,
    at: Instant?,
    read: Boolean?,
    reading: Boolean,
    canOpen: Boolean,
    avatar: @Composable () -> Unit,
    onRead: () -> Unit,
    onOpen: () -> Unit,
) {
    ListItem(
        overlineContent = { Text(server, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        headlineContent = {
            Text(
                author.ifBlank { ui(R.string.message) } +
                    (if (channel.isNotBlank()) " · $channel" else ""),
                fontWeight = if (read == false) FontWeight.SemiBold else FontWeight.Normal,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        },
        supportingContent = {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(
                    body.ifBlank { ui(R.string.new_message) },
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                )
                if (at != null)
                    Text(
                        at.atZone(ZoneId.systemDefault())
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
        leadingContent = avatar,
        trailingContent = {
            if (read != true)
                IconButton(enabled = !reading, onClick = onRead) {
                    Icon(Icons.Outlined.Done, ui(R.string.mark_notification_as_read))
                }
            else Icon(Icons.Outlined.ChevronRight, null)
        },
        colors =
            ListItemDefaults.colors(
                containerColor =
                    if (read == false) MaterialTheme.colorScheme.primaryContainer.copy(alpha = .4f)
                    else MaterialTheme.colorScheme.surfaceContainerLow
            ),
        modifier =
            Modifier.testTag("notification-$key")
                .clip(RoundedCornerShape(20.dp))
                .semantics {
                    stateDescription =
                        when (read) {
                            true -> uiLabel("Read")
                            false -> ui(R.string.unread)
                            null -> ui(R.string.sdk_notification_read_unknown)
                        }
                }
                .clickable(
                    enabled = canOpen,
                    onClickLabel = ui(R.string.open_notification_message),
                    onClick = onOpen,
                ),
    )
}
