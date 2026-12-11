package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ArrowUpward
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp

/**
 * Send, available once there is text or a file. Its message options (custom embeds) wait for the
 * SDK's embed checks and draft preview (Christian, 2026-12-11).
 */
@Composable
internal fun ComposerSendButton(
    canSend: Boolean,
    enabled: Boolean,
    busy: Boolean,
    onSend: () -> Unit,
) {
    Surface(
        modifier =
            Modifier.size(48.dp)
                .clickable(
                    enabled = enabled && canSend,
                    role = Role.Button,
                    onClickLabel = ui(R.string.send_message),
                    onClick = onSend,
                ),
        shape = CircleShape,
        color =
            if (enabled && canSend) MaterialTheme.colorScheme.primary
            else MaterialTheme.colorScheme.surfaceContainerHigh,
    ) {
        Box(contentAlignment = Alignment.Center) {
            if (busy) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
            else Icon(Icons.Outlined.ArrowUpward, ui(R.string.send_message))
        }
    }
}
