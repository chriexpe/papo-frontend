package com.papo.sdk

import com.papo.sdk.generated.FfiSecretStoreException
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.suspendCancellableCoroutine

/**
 * Serial, bounded platform work. Cancellation abandons a waiter, never an already executing
 * mutation.
 *
 * A later read runs after every older admitted mutation either finished or was skipped before it
 * started. The owner's lock is released only when the worker actually terminates; a deadline cannot
 * turn an active platform call into a completed credential fence.
 */
internal class CredentialExecutor(private val onStopped: () -> Unit, queueCapacity: Int = 64) {
    private val stopped = CompletableDeferred<Unit>()
    private val worker =
        object :
            ThreadPoolExecutor(
                1,
                1,
                0L,
                TimeUnit.MILLISECONDS,
                ArrayBlockingQueue(queueCapacity),
                { work -> Thread(work, "papo-sdk-keystore").apply { isDaemon = true } },
                ThreadPoolExecutor.AbortPolicy(),
            ) {
            override fun terminated() {
                try {
                    onStopped()
                    stopped.complete(Unit)
                } catch (_: Exception) {
                    stopped.completeExceptionally(FfiSecretStoreException.Failed())
                }
            }
        }

    init {
        worker.prestartCoreThread()
    }

    suspend fun <T> execute(operation: () -> T): T {
        try {
            return suspendCancellableCoroutine { waiter ->
                val request = Runnable {
                    if (waiter.isActive) {
                        try {
                            waiter.resume(operation())
                        } catch (failure: Exception) {
                            waiter.resumeWithException(credentialFailure(failure))
                        }
                    }
                }
                waiter.invokeOnCancellation { worker.remove(request) }
                try {
                    worker.execute(request)
                    if (!waiter.isActive) worker.remove(request)
                } catch (_: RejectedExecutionException) {
                    waiter.resumeWithException(FfiSecretStoreException.Unavailable())
                }
            }
        } catch (_: CancellationException) {
            // Keep structured Kotlin cancellation. UniFFI may format this exception after its Rust
            // waiter is dropped, so discard a caller-provided message or cause containing details.
            throw CancellationException("credential request canceled")
        }
    }

    fun stop() {
        worker.shutdown()
    }

    suspend fun awaitStopped() {
        stopped.await()
    }
}

/** Platform exception messages may contain paths or credential data and never cross the ABI. */
internal fun credentialFailure(failure: Exception): FfiSecretStoreException =
    when (failure) {
        is FfiSecretStoreException -> failure
        is SecurityException -> FfiSecretStoreException.AccessDenied()
        else -> FfiSecretStoreException.Failed()
    }
