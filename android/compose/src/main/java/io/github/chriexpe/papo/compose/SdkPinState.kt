package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch

/** Original channel capability and its complete shared pin image; unknown remains unknown. */
@Stable
internal class SdkPinsRows {
    internal var attempt: Any? = null
    var source by mutableStateOf<FfiPins?>(null)
        internal set

    var value by mutableStateOf<FfiPinsState>(FfiPinsState.Unknown)
        internal set

    var loading by mutableStateOf(true)
        internal set

    var failure by mutableStateOf(false)
        internal set

    var closed by mutableStateOf(false)
        internal set

    var refresh by mutableIntStateOf(0)
        private set

    fun retry() {
        refresh++
    }

    fun contains(id: String): Boolean? =
        (value as? FfiPinsState.Known)?.messages?.any { it.snapshot().id == id }
}

@Composable
internal fun rememberSdkPins(owner: SdkSessionOwner, channelId: String): SdkPinsRows {
    val state = remember(owner, channelId) { SdkPinsRows() }
    val scope = rememberSdkSurfaceScope(owner)
    DisposableEffect(owner, channelId, state.refresh) {
        val attempt = Any().also { state.attempt = it }
        val job =
            scope.launch(start = CoroutineStart.UNDISPATCHED) {
                state.loading = true
                state.failure = false
                state.closed = false
                state.value = FfiPinsState.Unknown
                var pins: FfiPins? = null
                var subscription: FfiPinsSubscription? = null
                try {
                    pins = owner.session.openPins(channelId)
                    subscription = pins.subscribe()
                    if (state.attempt !== attempt) return@launch
                    state.value = subscription.snapshot()
                    state.source = pins
                    while (true) {
                        val event = subscription.next()
                        if (state.attempt !== attempt) break
                        when (event) {
                            is FfiPinsEvent.Update -> state.value = event.state
                            is FfiPinsEvent.Closed,
                            null -> {
                                state.value = FfiPinsState.Unknown
                                state.closed = true
                                break
                            }
                        }
                    }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    if (state.attempt === attempt) {
                        state.failure = true
                        state.value = FfiPinsState.Unknown
                    }
                } finally {
                    if (state.source === pins) state.source = null
                    subscription?.use { it.cancel() }
                    pins?.use { it.release() }
                    if (state.attempt === attempt) state.loading = false
                }
            }
        onDispose {
            if (state.attempt === attempt) state.attempt = null
            job.cancel()
        }
    }
    val pins = state.source
    val attempt = state.attempt
    DisposableEffect(pins, attempt) {
        val job = pins?.let { original ->
            scope.launch {
                if (state.attempt !== attempt || state.source !== original) return@launch
                state.loading = true
                state.failure = false
                try {
                    original.refresh()
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    if (state.attempt === attempt && state.source === original) state.failure = true
                } finally {
                    if (state.attempt === attempt && state.source === original)
                        state.loading = false
                }
            }
        }
        onDispose { job?.cancel() }
    }
    return state
}

/** Retains only the original native pin click, including an ambiguous result across recreation. */
internal class SdkPinActionState(private val owner: SdkSessionOwner) :
    ViewModel(owner.childScope()) {
    var busy by mutableStateOf(false)
        private set

    var error by mutableStateOf<Int?>(null)
        private set

    var uncertain by mutableStateOf(false)
        private set

    var acknowledged by mutableIntStateOf(0)
        private set

    fun submit(message: FfiMessage, pinned: Boolean?, change: FfiPinChange) {
        if (busy || uncertain || owner.isRetiring) return
        val view = message.snapshot()
        val channel = view.channelId ?: return
        val id = view.id ?: return
        busy = true
        error = null
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            var saved = false
            try {
                if (owner.session.messagePresentation(message, pinned).actions.pin != change) {
                    error = R.string.couldn_t_update_this_pin_try_again
                    return@launch
                }
                val result =
                    owner.session.operations().use {
                        when (change) {
                            FfiPinChange.PIN -> it.pinMessage(channel, id)
                            FfiPinChange.UNPIN -> it.unpinMessage(channel, id)
                            else -> return@launch
                        }
                    }
                result.context.use {
                    if (result.kind != FfiOperationResultKind.ACKNOWLEDGED)
                        throw FfiOperationException.InvalidData()
                    // A positive receipt survives a later refresh/generation failure.
                    saved = true
                    acknowledged++
                    it.validate()
                    if (
                        result.refresh is FfiRefreshStatus.Warning ||
                            result.refresh == FfiRefreshStatus.Unsupported
                    )
                        error = R.string.sdk_pin_saved_refresh_failed
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (saved) error = R.string.sdk_pin_saved_refresh_failed
                else {
                    uncertain = failure is FfiOperationException.Unknown
                    error =
                        if (uncertain) R.string.sdk_message_outcome_unknown
                        else R.string.couldn_t_update_this_pin_try_again
                }
            } finally {
                busy = false
            }
        }
    }
}
