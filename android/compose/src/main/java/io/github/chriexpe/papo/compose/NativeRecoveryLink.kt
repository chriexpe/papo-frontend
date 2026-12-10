package io.github.chriexpe.papo.compose

import android.content.ClipData
import android.content.ClipboardManager
import android.os.PersistableBundle
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp

/** A one-time link is displayed only by its currently mounted native dialog. */
internal class RecoveryLinkDisplay(val url: String, val expiresAt: String)

@Composable
internal fun NativeGenerateRecoveryLink(
    name: String,
    receipt: RecoveryLinkDisplay?,
    busy: Boolean,
    error: String,
    onGenerate: () -> Unit,
    canGenerate: Boolean = true,
    onDismiss: () -> Unit,
) {
    var copied by remember { mutableStateOf(false) }
    val context = LocalContext.current
    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        modifier = Modifier.testTag("generate-recovery-link"),
        title = {
            Text(
                if (receipt == null) ui(R.string.generate_recovery_link)
                else ui(R.string.recovery_link_ready)
            )
        },
        text = {
            Column(
                Modifier.heightIn(max = 360.dp).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(ui(R.string.account_name, name))
                if (receipt == null) Text(ui(R.string.recovery_generate_description))
                else {
                    Text(ui(R.string.share_this_link_privately_with_the_account_owner))
                    Text(receipt!!.url, style = MaterialTheme.typography.bodySmall)
                    Text(
                        ui(R.string.expires_at, recoveryExpiry(receipt!!.expiresAt)),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                if (error.isNotBlank()) Text(error, color = MaterialTheme.colorScheme.error)
                if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
            }
        },
        confirmButton = {
            if (receipt == null)
                TextButton(
                    enabled = !busy && canGenerate,
                    onClick = onGenerate,
                ) {
                    Text(ui(R.string.generate_link))
                }
            else
                TextButton(
                    onClick = {
                        val clip =
                            ClipData.newPlainText(ui(R.string.papo_recovery_link), receipt!!.url)
                        clip.description.extras =
                            PersistableBundle().apply {
                                putBoolean("android.content.extra.IS_SENSITIVE", true)
                            }
                        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
                        copied = true
                    }
                ) {
                    Text(if (copied) ui(R.string.copied) else ui(R.string.copy_link))
                }
        },
        dismissButton = {
            TextButton(enabled = !busy, onClick = onDismiss) {
                Text(if (receipt == null) ui(R.string.cancel) else ui(R.string.done))
            }
        },
    )
}
