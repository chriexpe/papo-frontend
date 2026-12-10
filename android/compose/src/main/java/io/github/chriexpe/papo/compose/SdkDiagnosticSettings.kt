package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext
import com.papo.sdk.generated.FfiClient
import com.papo.sdk.generated.FfiConnectionState

/**
 * Shared connection facts and Desktop's cache-clear action; cache-only measurement is unavailable.
 */
@Composable
internal fun SdkDiagnosticSettings(
    owner: SdkSessionOwner,
    client: FfiClient,
    serverName: String,
    address: String,
    feedback: (String) -> Unit,
) {
    val context = LocalContext.current
    val connection = rememberSdkProfileConnection(owner)
    NativeDiagnosticSettings(
        name = serverName,
        address = address,
        connection =
            when (connection) {
                FfiConnectionState.Online -> "online"
                FfiConnectionState.Connecting -> "connecting"
                is FfiConnectionState.Backoff -> "reconnecting"
                FfiConnectionState.Offline -> "offline"
                else -> ui(R.string.unknown)
            },
        cacheBytes = null,
        onReconnect = {
            try {
                owner.session.reconnect()
            } catch (failure: Exception) {
                feedback(accountFailureMessage(failure))
            }
        },
        onClearCache = {
            if (!client.clearSignedInMediaCache())
                throw java.io.IOException(ui(R.string.couldn_t_clear_cache))
            MediaImages.loader(context).memoryCache?.clear()
        },
        feedback = feedback,
    )
}
