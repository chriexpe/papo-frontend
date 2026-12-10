package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch

/** Native visibility under the exact session job, which is joined before its wrapper is closed. */
@Composable
internal fun <Event> SdkSessionObservation(
    owner: SdkSessionOwner,
    source: Flow<Event>,
    onFailure: (Exception) -> Unit,
    apply: (Event) -> Unit,
) {
    val lifecycle = LocalLifecycleOwner.current
    // Old sources retain their own callback holders while cancellation joins; a replacement
    // owner must never receive an old account's last delivery through an updated callback.
    val failureHandler = key(owner, source) { rememberUpdatedState(onFailure) }
    val applyCurrent = key(owner, source) { rememberUpdatedState(apply) }
    DisposableEffect(owner, lifecycle, source) {
        val collection =
            owner.coroutineScope.launch {
                try {
                    lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
                        source.collect { applyCurrent.value(it) }
                    }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (failure: Exception) {
                    failureHandler.value(failure)
                }
            }
        onDispose { collection.cancel() }
    }
}
