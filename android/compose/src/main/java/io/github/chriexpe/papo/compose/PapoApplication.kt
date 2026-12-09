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

/** Owns the process-wide client; Activities own only presentation and their subscriptions. */
class PapoApplication : Application(), ViewModelStoreOwner {
    override val viewModelStore = ViewModelStore()
    internal val updates: AppUpdates by lazy { AppUpdates(this) }

    // Only the migrated shell may request this client. The legacy shell continues below until
    // that cutover, so installing the SDK build dependency does not open a second live runtime.
    internal val sdk: Deferred<AndroidSdkClient> by lazy {
        CoroutineScope(SupervisorJob() + Dispatchers.IO).async {
            val config =
                ffiClientConfig(filesDir.resolve("sdk-profile").absolutePath)
                    .copy(
                        giphyApiKey =
                            BuildConfig.GIPHY_API_KEY.takeIf { it.isNotEmpty() }?.let(::SecretBytes)
                    )
            NativeVideo.openClient(this@PapoApplication, config)
        }
    }

    // Removed at the final entry-point switch, after every route is SDK-backed. Migrated screens
    // never obtain this legacy owner.
    val model: PapoViewModel
        get() =
            ViewModelProvider(this, ViewModelProvider.AndroidViewModelFactory.getInstance(this))[
                PapoViewModel::class.java]

    override fun onCreate() {
        super.onCreate()
        AppLanguage.update(this)
    }
}
