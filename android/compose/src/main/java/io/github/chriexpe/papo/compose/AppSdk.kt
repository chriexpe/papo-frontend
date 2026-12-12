package io.github.chriexpe.papo.compose

import android.app.Application
import android.net.ConnectivityManager
import android.net.Network
import com.papo.sdk.AndroidSdkClient
import com.papo.sdk.NativeVideo
import com.papo.sdk.SecretBytes
import com.papo.sdk.generated.FfiClient
import com.papo.sdk.generated.ffiClientConfig
import java.io.File
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** Local profile readiness only. Each account restores independently after Ready. */
internal sealed interface SdkOpening {
    data object Opening : SdkOpening

    data class Ready(val sdk: AndroidSdkClient) : SdkOpening {
        val client: FfiClient
            get() = sdk.client
    }

    /** The profile could not open; nothing was migrated or deleted. Retrying is explicit. */
    data class Failed(val failure: Exception) : SdkOpening
}

/**
 * The application's one SDK owner: opens the shared client in the final native image once per
 * process and publishes whether the local profile is ready. Accounts, sessions, registry,
 * credentials and every domain fact stay in the SDK; screens observe them through their own
 * lifecycle-bound subscriptions.
 */
internal class AppSdk(private val application: Application) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val mutableOpening = MutableStateFlow<SdkOpening>(SdkOpening.Opening)
    val opening: StateFlow<SdkOpening> = mutableOpening.asStateFlow()

    init {
        open()
        application
            .getSystemService(ConnectivityManager::class.java)
            ?.registerDefaultNetworkCallback(
                object : ConnectivityManager.NetworkCallback() {
                    override fun onAvailable(network: Network) {
                        scope.launch { reconnectAll() }
                    }
                }
            )
    }

    /**
     * Asks every saved account to reconnect now, as desktop does after a resume or a network
     * change: an open socket may be dead without knowing it. The SDK keeps its own backoff; a hint
     * only shortens the wait, and a signed-out account refuses it.
     */
    fun reconnectAll() {
        val client = (opening.value as? SdkOpening.Ready)?.client ?: return
        scope.launch(Dispatchers.IO) {
            val registry = runCatching { client.observeServers() }.getOrNull() ?: return@launch
            try {
                registry.snapshot().accounts.forEach { account ->
                    runCatching { client.reconnectAccount(account.id) }
                }
            } finally {
                registry.cancel()
                registry.close()
            }
        }
    }

    /** Opens again after a failure. A ready or opening profile is left alone. */
    fun retry() {
        if (mutableOpening.value is SdkOpening.Failed) open()
    }

    private fun open() {
        mutableOpening.value = SdkOpening.Opening
        scope.launch {
            mutableOpening.value =
                try {
                    SdkOpening.Ready(NativeVideo.openClient(application, configuration()))
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (failure: Exception) {
                    SdkOpening.Failed(failure)
                }
        }
    }

    private fun configuration() =
        ffiClientConfig(profileDirectory(application).absolutePath).let { config ->
            val giphy = BuildConfig.GIPHY_API_KEY
            if (giphy.isEmpty()) config
            else config.copy(giphyApiKey = SecretBytes(giphy.toByteArray()))
        }

    companion object {
        /**
         * A fresh SDK profile beside, never inside, the previous client's private files. Those old
         * files are left untouched: the SDK neither imports nor deletes them.
         */
        fun profileDirectory(application: Application) = File(application.noBackupFilesDir, "sdk")
    }
}
