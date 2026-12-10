package io.github.chriexpe.papo.compose

import androidx.compose.runtime.staticCompositionLocalOf
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import com.papo.sdk.generated.FfiSession
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.withContext

internal val LocalSdkSessionOwner = staticCompositionLocalOf<SdkSessionOwner?> { null }

/** Retained native screen lifetime for one exact SDK session; never rebound by account identity. */
internal class SdkSessionOwner(
    val session: FfiSession,
    parentScope: CoroutineScope,
) : ViewModelStoreOwner {
    val account = session.account()
    private val job = SupervisorJob(parentScope.coroutineContext[Job])
    val coroutineScope = CoroutineScope(job + Dispatchers.Main.immediate)
    override val viewModelStore = ViewModelStore()
    private val beforeClose = linkedSetOf<suspend () -> Unit>()
    private val retired = CompletableDeferred<Unit>()
    var isRetiring = false
        private set

    /** Each form owns its child scope, so clearing one ViewModel leaves its sibling forms alive. */
    fun childScope(): CoroutineScope =
        CoroutineScope(SupervisorJob(job) + Dispatchers.Main.immediate)

    /** Register a native final draft flush; the callback handles its own expected save failures. */
    fun beforeClose(action: suspend () -> Unit): AutoCloseable {
        check(!isRetiring) { "session screens are retiring" }
        beforeClose += action
        return AutoCloseable { beforeClose -= action }
    }

    /**
     * Clear native controllers and join their cancelled work before releasing the foreign handle.
     */
    suspend fun close() {
        withContext(NonCancellable) {
            if (isRetiring) {
                retired.await()
                return@withContext
            }
            isRetiring = true
            try {
                try {
                    for (flush in beforeClose.toList()) flush()
                } finally {
                    beforeClose.clear()
                    try {
                        viewModelStore.clear()
                    } finally {
                        try {
                            job.cancelAndJoin()
                        } finally {
                            session.close()
                        }
                    }
                }
            } finally {
                retired.complete(Unit)
            }
        }
    }
}
