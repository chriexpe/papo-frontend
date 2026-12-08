package com.papo.sdk

import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import com.papo.sdk.generated.FfiAuth
import com.papo.sdk.generated.FfiAuthState
import com.papo.sdk.generated.FfiConnectionStatus
import com.papo.sdk.generated.FfiSession
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.buffer
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.launch

/**
 * Collects an SDK subscription without native callbacks or a second state authority.
 *
 * Each collector acquires its own atomic initial snapshot/subscription. At most one delivery waits
 * in Kotlin; subsequent lag stays in the SDK's bounded stream and produces its canonical Reset.
 * Cancellation first revokes the subscription and then releases the generated native wrapper.
 */
fun <Subscription : AutoCloseable, Event> sdkObservation(
    open: suspend () -> Subscription,
    next: suspend (Subscription) -> Event?,
    cancel: (Subscription) -> Unit,
    initial: (Subscription) -> Event? = { null },
): Flow<Event> =
    flow {
            val subscription = open()
            try {
                initial(subscription)?.let { emit(it) }
                while (true) {
                    val event = next(subscription) ?: break
                    emit(event)
                }
            } finally {
                try {
                    cancel(subscription)
                } finally {
                    subscription.close()
                }
            }
        }
        .flowOn(Dispatchers.Default)
        .buffer(0)

/** Local account authentication remains independent of other accounts' restoration. */
fun FfiAuth.states(): Flow<FfiAuthState> =
    sdkObservation(open = { observe() }, next = { it.next() }, cancel = { it.cancel() })

/** Connection status does not imply that background history/read catch-up has completed. */
fun FfiSession.connectionStates(): Flow<FfiConnectionStatus> =
    sdkObservation(
        open = { observeConnection() },
        next = { it.next() },
        cancel = { it.cancel() },
    )

/**
 * Applies observations on Android's main thread only while this concrete UI owner is active.
 *
 * repeatOnLifecycle cancels and joins the old collection before restarting it. Screens choose their
 * native editor/scroll lifetimes; this adapter never advances reading or retargets an old session.
 * Capture the concrete State in apply. Never look up a mutable current-account/current-window State
 * from an old collector; each source replacement installs a fresh State after closing the old one.
 */
fun <Event> Flow<Event>.collectWhileActive(
    owner: LifecycleOwner,
    minimumState: Lifecycle.State = Lifecycle.State.STARTED,
    apply: (Event) -> Unit,
): Job =
    owner.lifecycleScope.launch(Dispatchers.Main.immediate) {
        owner.repeatOnLifecycle(minimumState) { collect { apply(it) } }
    }
