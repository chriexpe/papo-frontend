package io.github.chriexpe.papo.compose

import android.content.ClipData
import android.content.ClipboardManager
import android.os.PersistableBundle
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*

@Composable
internal fun SdkGenerateRecoveryLink(
    session: FfiSession,
    id: String,
    name: String,
    onDismiss: () -> Unit,
) {
    val form = rememberSdkForm(session, "recovery/$id") { SdkOperationForm(session) }
    // A secret is visible only to this mounted dialog. A late result keeps its receipt but cannot
    // repopulate a closed/recreated sheet with a one-time credential.
    var link by remember(form) { mutableStateOf<FfiPasswordResetLink?>(null) }
    var copied by remember(form) { mutableStateOf(false) }
    val context = LocalContext.current
    DisposableEffect(form) {
        onDispose {
            link?.close()
            link = null
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        modifier = Modifier.testTag("generate-recovery-link"),
        title = {
            Text(
                ui(
                    if (link == null) R.string.generate_recovery_link
                    else R.string.recovery_link_ready
                )
            )
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(ui(R.string.account_name, name))
                Text(
                    ui(
                        if (link == null) R.string.recovery_generate_description
                        else R.string.share_this_link_privately_with_the_account_owner
                    )
                )
                link?.let { Text(ui(R.string.expires_at, recoveryExpiry(it.expiresAt()))) }
                SdkOperationStatus(form)
            }
        },
        confirmButton = {
            if (link != null)
                TextButton(
                    onClick = {
                        val bytes = link!!.exposeUrl().copyBytes()
                        try {
                            copySdkSecret(
                                context,
                                ui(R.string.papo_recovery_link),
                                bytes.toString(Charsets.UTF_8),
                            )
                            copied = true
                        } finally {
                            bytes.fill(0)
                        }
                    }
                ) {
                    Text(ui(if (copied) R.string.copied else R.string.copy_link))
                }
            else
                TextButton(
                    enabled = form.canSubmit,
                    onClick = {
                        form.submit(
                            accept = { value ->
                                link =
                                    ((value as? FfiOperationValue.PasswordReset)?.value
                                            as? FfiPasswordResetPreparation.Link)
                                        ?.link
                                link != null
                            }
                        ) {
                            it.preparePasswordReset(id)
                        }
                    },
                ) {
                    Text(ui(R.string.generate_link))
                }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(ui(R.string.done)) } },
    )
}

internal fun copySdkSecret(context: android.content.Context, label: String, text: String) {
    val clip = ClipData.newPlainText(label, text)
    clip.description.extras =
        PersistableBundle().apply {
            putBoolean("android.content.extra.IS_SENSITIVE", true)
        }
    context.getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
}
