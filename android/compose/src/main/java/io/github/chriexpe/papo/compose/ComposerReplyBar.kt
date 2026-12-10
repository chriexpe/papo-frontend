package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * Original native reply strip. The notification switch keeps the existing desktop mock behavior.
 */
@Composable
internal fun ComposerReplyBar(
    label: String,
    notify: Boolean,
    onOpen: () -> Unit,
    onNotify: (Boolean) -> Unit,
    onClose: () -> Unit,
) {
    Row(
        Modifier.testTag("composer-reply")
            .clickable(
                role = Role.Button,
                onClickLabel = ui(R.string.open_original_message),
                onClick = onOpen,
            )
            .padding(start = 18.dp, top = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            Icons.Outlined.Reply,
            null,
            Modifier.size(18.dp),
            tint = MaterialTheme.colorScheme.primary,
        )
        Text(
            label,
            Modifier.weight(1f).padding(start = 8.dp),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.labelMedium,
        )
        IconToggleButton(notify, onNotify, Modifier.testTag("reply-notification-toggle")) {
            Icon(
                if (notify) Icons.Outlined.AlternateEmail else Icons.Outlined.NotificationsOff,
                ui(if (notify) R.string.reply_mention_on else R.string.reply_mention_off),
                Modifier.size(18.dp),
                tint =
                    if (notify) MaterialTheme.colorScheme.primary
                    else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        IconButton(onClick = onClose) {
            Icon(Icons.Outlined.Close, ui(R.string.cancel_reply), Modifier.size(18.dp))
        }
    }
}
