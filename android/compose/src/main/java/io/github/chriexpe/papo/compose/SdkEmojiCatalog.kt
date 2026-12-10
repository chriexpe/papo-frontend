package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation

/** One original catalog handle; consumers share its SDK index instead of rebuilding a catalog. */
@Stable
internal class SdkEmojiCatalogState(val owner: SdkSessionOwner) : State<FfiEmojiCatalog?> {
    override var value by mutableStateOf<FfiEmojiCatalog?>(null)
        internal set

    var failed by mutableStateOf(false)
        internal set

    var closed by mutableStateOf(false)
        internal set
}

internal val LocalSdkEmojiCatalog = compositionLocalOf<SdkEmojiCatalogState?> { null }

@Composable
internal fun rememberSdkEmojiCatalog(owner: SdkSessionOwner): SdkEmojiCatalogState {
    LocalSdkEmojiCatalog.current
        ?.takeIf { it.owner === owner }
        ?.let {
            return it
        }
    val state = remember(owner) { SdkEmojiCatalogState(owner) }
    val source =
        remember(owner) {
            sdkObservation(
                open = { owner.session.observeEmojiCatalog() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        }
    SdkSessionObservation(owner, source, onFailure = { state.failed = true }) { update ->
        when (update) {
            is FfiEmojiCatalogUpdate.Ready -> {
                state.value = update.catalog
                state.failed = false
            }
            FfiEmojiCatalogUpdate.Closed -> {
                state.value = null
                state.closed = true
            }
            FfiEmojiCatalogUpdate.Fault -> state.failed = true
        }
    }
    val held = state.value
    DisposableEffect(owner, held) { onDispose { held?.close() } }
    return state
}
