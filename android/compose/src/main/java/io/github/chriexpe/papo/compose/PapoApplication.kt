package io.github.chriexpe.papo.compose

import android.app.Application
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** The SDK owner belongs to the process; it survives Activity recreation. */
class PapoApplication : Application() {
    internal val updates: AppUpdates by lazy { AppUpdates(this) }
    internal val sdk: AppSdk by lazy { AppSdk(this) }

    // A recovery link offered by an intent or an in-app link, until its dialog consumes it. The
    // token lives only in memory.
    private val mutableRecoveryLink = MutableStateFlow<String?>(null)
    internal val recoveryLink: StateFlow<String?> = mutableRecoveryLink.asStateFlow()

    internal fun offerRecovery(link: String) {
        mutableRecoveryLink.value = link
    }

    internal fun consumeRecovery() {
        mutableRecoveryLink.value = null
    }

    override fun onCreate() {
        super.onCreate()
        AppLanguage.update(this)
    }
}
