@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.HideSource
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import io.github.chriexpe.papo.core.SocialException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

@Composable
internal fun DirectMessageOptions(
    server: ServerState,
    model: PapoViewModel,
    channel: Conversation,
    onDismiss: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 24.dp).navigationBarsPadding(),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(channel.name, style = MaterialTheme.typography.titleLarge)
            Text(
                ui(R.string.hide_dm_explanation),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (error.isNotBlank()) SettingsError(error)
            TextButton(
                enabled = !busy,
                modifier = Modifier.testTag("hide-direct-message"),
                onClick = {
                    busy = true
                    error = ""
                    scope.launch {
                        try {
                            model.hideDirectMessage(server, channel.id)
                            onDismiss()
                        } catch (e: CancellationException) {
                            throw e
                        } catch (e: Exception) {
                            error = socialFailure(e)
                        } finally {
                            busy = false
                        }
                    }
                },
            ) {
                Icon(Icons.Outlined.HideSource, null)
                Spacer(Modifier.width(8.dp))
                Text(ui(R.string.hide_conversation))
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}

/** Protocol failures remain semantic across UniFFI; only presentation is translated. */
internal fun socialFailure(error: Exception): String =
    when (error) {
        is SocialException.AccountChanged -> ui(R.string.account_changed)
        is SocialException.InvalidTarget -> ui(R.string.social_target_unavailable)
        is SocialException.Blocked -> ui(R.string.dm_blocked)
        is SocialException.SignedOut -> ui(R.string.social_sign_in_again)
        is SocialException.Unavailable -> ui(R.string.social_network_failure)
        else -> ui(R.string.social_request_failed)
    }
