package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*

@Composable
internal fun NativeWebhookIdentityEditor(
    account: Any,
    hooks: NativeWebhookManagementDisplay,
    id: String,
    dirty: (Boolean) -> Unit,
    saved: () -> Unit,
    avatar: NativeWebhookAvatarDisplay?,
    opening: Boolean,
    imageError: String,
    onRefresh: () -> Unit,
    onPick: () -> Unit,
    onClearAvatar: () -> Unit,
    onSave: (String, Boolean, () -> Unit) -> Unit,
    externalAvatar: @Composable (NativeWebhookDisplay, Modifier) -> Unit,
    imageEditor: @Composable (() -> Unit) -> Unit,
) {
    val hook = hooks.hooks.firstOrNull { it.id == id }
    if (hook == null) {
        if (hooks.loading) LinearProgressIndicator(Modifier.fillMaxWidth())
        else SettingsError(hooks.error.ifBlank { ui(R.string.webhook_missing) }, onRefresh)
        return
    }
    key(account, id) {
        var nickname by rememberSaveable { mutableStateOf(hook.displayName) }
        var removed by rememberSaveable { mutableStateOf(false) }
        val context = LocalContext.current
        val changed = nickname != hook.displayName || avatar != null || removed
        LaunchedEffect(changed) { dirty(changed) }
        Column(
            Modifier.fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(20.dp)
                .testTag("edit-webhook"),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(hook.name, style = MaterialTheme.typography.titleLarge)
            if (hooks.error.isNotBlank()) SettingsError(hooks.error)
            if (imageError.isNotBlank()) SettingsError(imageError)
            if (opening) LinearProgressIndicator(Modifier.fillMaxWidth())
            OutlinedTextField(
                nickname,
                { nickname = it },
                Modifier.fillMaxWidth().testTag("webhook-nickname"),
                enabled = !hooks.busy && !hooks.creationUnconfirmed && hooks.canSubmit,
                label = { Text(ui(R.string.display_name)) },
                placeholder = { Text(hook.name) },
                singleLine = true,
                isError =
                    !administrationTextAccepts(
                        FfiAdministrationText.WEBHOOK_DISPLAY_NAME,
                        nickname,
                    ),
                supportingText = { Text(ui(R.string.webhook_nickname_hint)) },
            )
            if (avatar != null) {
                avatar.preview(Modifier.size(112.dp))
            } else if (!removed) {
                externalAvatar(hook, Modifier.size(80.dp))
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(
                    enabled =
                        !hooks.busy && !hooks.creationUnconfirmed && hooks.canSubmit && !opening,
                    onClick = onPick,
                ) {
                    Text(ui(R.string.change_photo))
                }
                TextButton(
                    enabled = !hooks.busy && !hooks.creationUnconfirmed && hooks.canSubmit,
                    onClick = {
                        onClearAvatar()
                        removed = true
                    },
                ) {
                    Text(ui(R.string.remove_photo))
                }
                if (avatar != null || removed)
                    TextButton(
                        enabled = !hooks.busy && !hooks.creationUnconfirmed && hooks.canSubmit,
                        onClick = {
                            onClearAvatar()
                            removed = false
                        },
                    ) {
                        Text(ui(R.string.webhook_keep_avatar))
                    }
            }
            Text(
                ui(R.string.webhook_avatar_hint),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Button(
                enabled =
                    changed &&
                        !hooks.busy &&
                        !hooks.creationUnconfirmed &&
                        hooks.canSubmit &&
                        !opening &&
                        administrationTextAccepts(
                            FfiAdministrationText.WEBHOOK_DISPLAY_NAME,
                            nickname,
                        ),
                modifier = Modifier.testTag("save-webhook-identity"),
                onClick = {
                    onSave(nickname, removed, saved)
                },
            ) {
                Text(ui(R.string.save_changes))
            }
        }
        imageEditor { removed = false }
    }
}
