package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/**
 * Last exact shared image and its publication status; a fault never pretends favorites are empty.
 */
internal data class SdkExpressionState(
    val library: FfiExpressionLibrary? = null,
    val fault: FfiExpressionFault? = null,
    val closed: Boolean = false,
)

internal val LocalSdkExpressions = compositionLocalOf<State<SdkExpressionState>?> { null }

@Composable
internal fun rememberSdkExpressions(owner: SdkSessionOwner): State<SdkExpressionState> {
    val state = remember(owner) { mutableStateOf(SdkExpressionState()) }
    val scope = rememberSdkSurfaceScope(owner)
    DisposableEffect(owner, scope) {
        val job = scope.launch {
            try {
                sdkObservation(
                        open = { owner.session.observeExpressions() },
                        initial = { it.snapshot() },
                        next = { it.next() },
                        cancel = { it.cancel() },
                    )
                    .collect { update ->
                        state.value =
                            when (update) {
                                is FfiExpressionUpdate.Reset ->
                                    SdkExpressionState(library = update.value)
                                is FfiExpressionUpdate.Fault ->
                                    state.value.copy(fault = update.reason)
                                FfiExpressionUpdate.Closed -> SdkExpressionState(closed = true)
                            }
                    }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                state.value = state.value.copy(fault = FfiExpressionFault.UNSUPPORTED)
            }
        }
        onDispose { job.cancel() }
    }
    return state
}
