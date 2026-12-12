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
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import com.papo.sdk.generated.FfiOperationValue
import com.papo.sdk.generated.FfiPasswordResetPreparation
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** A recovery link issued for someone else: its address and when it stops working. */
private class IssuedLink(val url: String, val expiresAt: String)

/**
 * The owner's Generate recovery link for [userId] (`preparePasswordReset`), in the established
 * dialog. The link is a secret: it lives only while the dialog is open, is kept out of screenshots
 * and is copied as sensitive. A failure is never retried by itself; a second link replaces the
 * first on the server.
 */
@Composable
internal fun RecoveryLinkDialog(
    scope: AccountScope,
    userId: String,
    name: String,
    onDismiss: () -> Unit,
) {
    var issued by remember { mutableStateOf<IssuedLink?>(null) }
    var busy by remember { mutableStateOf(false) }
    var failed by remember { mutableStateOf(false) }
    var copied by remember { mutableStateOf(false) }
    val context = LocalContext.current
    val coroutines = rememberCoroutineScope()
    val link = issued
    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        modifier = Modifier.testTag("generate-recovery-link"),
        title = {
            Text(
                if (link == null) ui(R.string.generate_recovery_link)
                else ui(R.string.recovery_link_ready)
            )
        },
        text = {
            Column(
                Modifier.heightIn(max = 360.dp).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(ui(R.string.account_name, name))
                if (link == null) Text(ui(R.string.recovery_generate_description))
                else {
                    Text(ui(R.string.share_this_link_privately_with_the_account_owner))
                    Text(link.url, style = MaterialTheme.typography.bodySmall)
                    Text(
                        ui(R.string.expires_at, recoveryExpiry(link.expiresAt)),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                if (failed)
                    Text(ui(R.string.recovery_unavailable), color = MaterialTheme.colorScheme.error)
                if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
            }
        },
        confirmButton = {
            if (link == null)
                TextButton(
                    enabled = !busy,
                    onClick = {
                        busy = true
                        failed = false
                        coroutines.launch {
                            try {
                                issued = issueLink(scope, userId)
                                failed = issued == null
                            } catch (cancellation: CancellationException) {
                                throw cancellation
                            } catch (_: Exception) {
                                failed = true
                            } finally {
                                busy = false
                            }
                        }
                    },
                ) {
                    Text(ui(R.string.generate_link))
                }
            else
                TextButton(
                    onClick = {
                        val clip = ClipData.newPlainText(ui(R.string.papo_recovery_link), link.url)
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
                Text(if (link == null) ui(R.string.cancel) else ui(R.string.done))
            }
        },
    )
}

/** Asks the SDK for [userId]'s link; none when the server issued no link. */
private suspend fun issueLink(scope: AccountScope, userId: String): IssuedLink? {
    val result = scope.session.operations().preparePasswordReset(userId)
    val preparation = (result.value as? FfiOperationValue.PasswordReset)?.value ?: return null
    try {
        val link = (preparation as? FfiPasswordResetPreparation.Link)?.link ?: return null
        return IssuedLink(String(link.exposeUrl().copyBytes()), link.expiresAt())
    } finally {
        preparation.destroy()
    }
}

/** A link's expiry in the reader's time zone and language; the server's text when unreadable. */
internal fun recoveryExpiry(raw: String): String = runCatching {
    java.time.OffsetDateTime.parse(raw)
        .atZoneSameInstant(java.time.ZoneId.systemDefault())
        .format(
            java.time.format.DateTimeFormatter.ofLocalizedDateTime(
                    java.time.format.FormatStyle.MEDIUM
                )
                .withLocale(AppLanguage.locale)
        )
}
    .getOrDefault(raw)
