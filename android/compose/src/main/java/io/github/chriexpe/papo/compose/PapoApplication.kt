package io.github.chriexpe.papo.compose

import android.app.Application
import androidx.work.WorkManager
import com.papo.sdk.AndroidSdkClient
import com.papo.sdk.NativeVideo
import com.papo.sdk.SecretBytes
import com.papo.sdk.generated.ffiClientConfig
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async

/** Owns process resources; screens retain only their original SDK capabilities and native state. */
class PapoApplication : Application() {
    internal val updates: AppUpdates by lazy { AppUpdates(this) }
    internal val processScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    // Opening the client establishes local profile readiness. Individual account restoration
    // remains independent and never blocks presentation of another account.
    internal val sdk: Deferred<AndroidSdkClient> by lazy {
        processScope.async {
            val config =
                ffiClientConfig(filesDir.resolve("sdk-profile").absolutePath)
                    .copy(
                        giphyApiKey =
                            BuildConfig.GIPHY_API_KEY.takeIf { it.isNotEmpty() }?.let(::SecretBytes)
                    )
            NativeVideo.openClient(this@PapoApplication, config)
        }
    }

    // Construction is inert. The production launcher and worker share this process consumer.
    internal val sdkMessageAlerts: Deferred<SdkMessageAlerts> by lazy {
        processScope.async(Dispatchers.Main.immediate) {
            SdkMessageAlerts(this@PapoApplication, sdk.await().client, processScope)
        }
    }

    override fun onCreate() {
        super.onCreate()
        AppLanguage.update(this)
        // Persisted legacy jobs must never open their former transport or domain owner.
        // Their retired worker also succeeds without work if it races this cancellation.
        WorkManager.getInstance(this).cancelAllWorkByTag("compose-reconcile")
    }
}
