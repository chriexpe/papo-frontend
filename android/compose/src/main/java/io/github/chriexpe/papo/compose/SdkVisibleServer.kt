package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

/**
 * Only this visible row's shown account supplies metadata; another account never fills its gaps.
 */
@Composable
internal fun SdkVisibleServer(
    client: FfiClient,
    account: FfiSavedAccount?,
    content: @Composable (FfiSession?, FfiAdmittedServer?) -> Unit,
) {
    if (account == null) {
        CompositionLocalProvider(LocalSdkSessionOwner provides null) { content(null, null) }
        return
    }
    key(client, account?.id) {
        val scope = rememberCoroutineScope()
        val lifecycle = LocalLifecycleOwner.current
        var owner by remember { mutableStateOf<SdkSessionOwner?>(null) }
        DisposableEffect(client, account?.id, lifecycle) {
            val collection =
                sdkObservation(
                        open = { client.observeSessionChanges() },
                        next = { if (it.next()) Unit else null },
                        cancel = { it.cancel() },
                    )
                    .collectWhileActive(lifecycle, onFailure = {}) {
                        if (
                            account != null && (owner == null || owner?.session?.isClosed() == true)
                        ) {
                            val previous = owner
                            owner = null
                            if (previous != null)
                                CoroutineScope(Dispatchers.Main.immediate).launch {
                                    previous.close()
                                }
                            try {
                                owner = SdkSessionOwner(client.session(account.id), scope)
                            } catch (_: FfiException.Unverified) {
                                // This row remains available while its own account restores
                                // independently.
                            } catch (_: FfiException.NotFound) {
                                // The applied registry will remove the old row.
                            }
                        }
                    }
            onDispose {
                collection.cancel()
                val original = owner
                owner = null
                if (original != null)
                    CoroutineScope(Dispatchers.Main.immediate).launch { original.close() }
            }
        }
        val original = owner
        if (original == null) content(null, null)
        else
            key(original) {
                var metadata by remember { mutableStateOf<FfiServerMetadata?>(null) }
                val source =
                    remember(original) {
                        sdkObservation(
                            open = { original.session.observeServerMetadata() },
                            initial = { it.snapshot() },
                            next = { it.next() },
                            cancel = { it.cancel() },
                        )
                    }
                SdkSessionObservation(original, source, onFailure = { metadata = null }) {
                    metadata = it
                }
                CompositionLocalProvider(LocalSdkSessionOwner provides original) {
                    content(original.session, metadata?.server)
                }
            }
    }
}
