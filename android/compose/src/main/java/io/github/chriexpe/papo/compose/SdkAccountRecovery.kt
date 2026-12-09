package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable
import com.papo.sdk.ServerListState
import com.papo.sdk.generated.FfiClient
import com.papo.sdk.generated.canonicalServerAddress

/**
 * The reset form keeps secrets in memory and submits only to its explicitly confirmed SDK server.
 */
@Composable
internal fun SdkAccountRecovery(
    client: FfiClient,
    registry: ServerListState,
    initialLink: String,
    initialServer: String,
    onDismiss: () -> Unit,
) {
    RecoveryForm(
        initialLink = initialLink,
        initialServer = initialServer,
        serverHint = { raw ->
            try {
                parseRecoveryIntent(raw)
                    .serverHint
                    ?.let { canonicalServerAddress(it).canonical }
                    .orEmpty()
            } catch (_: Exception) {
                null
            }
        },
        recover = { address, raw, password ->
            val link = parseRecoveryIntent(raw)
            val selected =
                try {
                    canonicalServerAddress(address)
                } catch (_: Exception) {
                    throw RecoveryInputException.InvalidServer()
                }
            link.serverHint?.let { hint ->
                val expected =
                    try {
                        canonicalServerAddress(hint)
                    } catch (_: Exception) {
                        throw RecoveryInputException.InvalidServer()
                    }
                if (expected.id != selected.id) throw RecoveryInputException.WrongServer()
            }
            val originalServer =
                registry.servers.items.firstOrNull { it.id == selected.id }?.id
                    ?: client.addServer(selected.canonical, unixMicrosNow()).id
            client.auth(originalServer).use { it.passwordReset(link.token, password) }
        },
        failureText = { failure ->
            when (failure) {
                is RecoveryInputException.InvalidLink -> ui(R.string.invalid_recovery_link)
                is RecoveryInputException.InvalidServer -> ui(R.string.invalid_server_address)
                is RecoveryInputException.WrongServer ->
                    ui(R.string.select_the_server_this_recovery_link_belongs_to)
                else -> accountFailureMessage(failure)
            }
        },
        onDismiss = onDismiss,
    )
}
