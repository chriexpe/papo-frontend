package io.github.chriexpe.papo.compose

import android.app.Application
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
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
class PapoApplication : Application(), ViewModelStoreOwner {
    override val viewModelStore = ViewModelStore()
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

    // Construction is inert. The final SDK launcher and its worker share this process consumer.
    internal val sdkMessageAlerts: Deferred<SdkMessageAlerts> by lazy {
        processScope.async(Dispatchers.Main.immediate) {
            SdkMessageAlerts(this@PapoApplication, sdk.await().client, processScope)
        }
    }

    // Temporary owner for the untouched legacy graph. The production cutover removes this
    // property together with its MainActivity, notification and worker callers.
    val model: PapoViewModel
        get() =
            ViewModelProvider(this, ViewModelProvider.AndroidViewModelFactory.getInstance(this))[
                PapoViewModel::class.java]

    override fun onCreate() {
        super.onCreate()
        AppLanguage.update(this)
    }
}
