package com.papo.sdk

import android.content.Context
import com.papo.sdk.generated.FfiClient
import com.papo.sdk.generated.FfiClientConfig
import com.papo.sdk.generated.FfiSecretStore
import com.papo.sdk.generated.FfiShutdownReport
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/** Owns one generated client and its Android credential executor; domain state stays in Rust. */
class AndroidSdkClient
private constructor(
    val client: FfiClient,
    private val credentials: AndroidSecretStore,
) {
    private val shutdownMutex = Mutex()
    private var shutdownReport: FfiShutdownReport? = null

    /**
     * Runs the SDK exit fence off the UI thread, then waits for actual credential worker
     * completion.
     *
     * The result is the SDK's storage/read report. Native media completion has its own explicit
     * handle/ReleasePending observations and must not be inferred from this report. Cancellation
     * cannot release the credential lock while an admitted OS mutation is still alive.
     */
    suspend fun shutdown(): FfiShutdownReport =
        withContext(NonCancellable + Dispatchers.IO) {
            shutdownMutex.withLock {
                val report =
                    shutdownReport
                        ?: client.shutdown().also {
                            client.close()
                            shutdownReport = it
                        }
                credentials.close()
                credentials.awaitClosed()
                report
            }
        }

    companion object {
        /**
         * Establishes local profile readiness. Observe accountAuth or waitForSession separately for
         * the particular authenticated account needed by the screen.
         */
        internal suspend fun open(
            context: Context,
            config: FfiClientConfig,
            openNative: (FfiClientConfig, FfiSecretStore) -> FfiClient,
        ): AndroidSdkClient {
            val credentials = AndroidSecretStore.open(context, config.dataRoot)
            var opened: FfiClient? = null
            try {
                withContext(Dispatchers.IO) { opened = openNative(config, credentials) }
                currentCoroutineContext().ensureActive()
                return AndroidSdkClient(checkNotNull(opened), credentials)
            } catch (failure: Throwable) {
                withContext(NonCancellable + Dispatchers.IO) {
                    try {
                        opened?.let {
                            try {
                                it.shutdown()
                            } finally {
                                it.close()
                            }
                        }
                    } finally {
                        credentials.close()
                        credentials.awaitClosed()
                    }
                }
                throw failure
            }
        }
    }
}
