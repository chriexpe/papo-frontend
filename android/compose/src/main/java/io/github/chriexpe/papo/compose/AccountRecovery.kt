package io.github.chriexpe.papo.compose

import android.content.ClipData
import android.content.ClipboardManager
import android.os.PersistableBundle
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import io.github.chriexpe.papo.core.RecoveryReceipt
import io.github.chriexpe.papo.core.recoverAccount
import io.github.chriexpe.papo.core.recoveryServer
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** UI-only adapter for the legacy entry and its interaction tests; delete at E10. */
@Composable
internal fun LegacyAccountRecovery(
    initialLink: String,
    initialServer: String,
    onDismiss: () -> Unit,
) {
    RecoveryForm(
        initialLink,
        initialServer,
        serverHint = { runCatching { recoveryServer(it) }.getOrNull() },
        recover = { server, link, password ->
            withContext(Dispatchers.IO) { recoverAccount(server, link, password) }
        },
        failureText = ::recoveryFailure,
        onDismiss = onDismiss,
    )
}

@Composable
internal fun GenerateRecoveryLink(
    server: ServerState,
    model: PapoViewModel,
    id: String,
    name: String,
    onDismiss: () -> Unit,
) {
    var receipt by remember { mutableStateOf<RecoveryReceipt?>(null) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    var copied by remember { mutableStateOf(false) }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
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
                    enabled = !busy,
                    onClick = {
                        busy = true
                        error = ""
                        scope.launch {
                            try {
                                receipt = model.passwordResetLink(server, id)
                            } catch (e: CancellationException) {
                                throw e
                            } catch (e: Exception) {
                                error = recoveryFailure(e)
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

/**
 * Server problem details remain server content; local validation and transport errors are semantic
 * UniFFI variants and receive Android presentation text.
 */
internal fun recoveryFailure(error: Exception): String =
    when (error) {
        is io.github.chriexpe.papo.core.RecoveryException.InvalidLink ->
            ui(R.string.invalid_recovery_link)
        is io.github.chriexpe.papo.core.RecoveryException.InvalidServer ->
            ui(R.string.invalid_server_address)
        is io.github.chriexpe.papo.core.RecoveryException.WrongServer ->
            ui(R.string.select_the_server_this_recovery_link_belongs_to)
        is io.github.chriexpe.papo.core.RecoveryException.EmptyPassword ->
            ui(R.string.enter_a_new_password)
        is io.github.chriexpe.papo.core.RecoveryException.NotOwner ->
            ui(R.string.only_the_server_owner_can_generate_recovery_links)
        is io.github.chriexpe.papo.core.RecoveryException.InvalidMember ->
            ui(R.string.choose_another_server_member)
        is io.github.chriexpe.papo.core.RecoveryException.AccountChanged ->
            ui(R.string.account_changed)
        is io.github.chriexpe.papo.core.RecoveryException.Network -> ui(R.string.recovery_network)
        is io.github.chriexpe.papo.core.RecoveryException.RateLimited ->
            ui(R.string.recovery_rate_limited)
        is io.github.chriexpe.papo.core.RecoveryException.Server ->
            ui(R.string.recovery_backend_error, error.details)
        else -> ui(R.string.recovery_unavailable)
    }
