@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ArrowUpward
import androidx.compose.material.icons.outlined.MoreHoriz
import androidx.compose.material.icons.outlined.ViewAgenda
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp

/**
 * Send, as before: with text, a file or an embed it sends; an empty composer's Send, or a long
 * press, opens the message options (custom embeds).
 */
@Composable
internal fun ComposerSendButton(
    canSend: Boolean,
    enabled: Boolean,
    busy: Boolean,
    onSend: () -> Unit,
    onEmbeds: () -> Unit,
) {
    var menu by remember { mutableStateOf(false) }
    Box {
        Surface(
            modifier =
                Modifier.size(48.dp)
                    .combinedClickable(
                        enabled = enabled,
                        role = Role.Button,
                        onClickLabel =
                            if (canSend) ui(R.string.send_message)
                            else ui(R.string.embed_message_options),
                        onClick = { if (canSend) onSend() else menu = true },
                        onLongClickLabel = ui(R.string.embed_message_options),
                        onLongClick = { menu = true },
                    ),
            shape = CircleShape,
            color =
                if (enabled && canSend) MaterialTheme.colorScheme.primary
                else MaterialTheme.colorScheme.surfaceContainerHigh,
        ) {
            Box(contentAlignment = Alignment.Center) {
                if (busy) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                else
                    Icon(
                        if (canSend) Icons.Outlined.ArrowUpward else Icons.Outlined.MoreHoriz,
                        if (canSend) ui(R.string.send_message)
                        else ui(R.string.embed_message_options),
                    )
            }
        }
        DropdownMenu(menu && enabled, onDismissRequest = { menu = false }) {
            DropdownMenuItem(
                text = { Text(ui(R.string.embed_manage)) },
                leadingIcon = { Icon(Icons.Outlined.ViewAgenda, null) },
                onClick = {
                    menu = false
                    onEmbeds()
                },
            )
        }
    }
}
