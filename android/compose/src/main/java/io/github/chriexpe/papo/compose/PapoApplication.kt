package io.github.chriexpe.papo.compose

import android.app.Application
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** The SDK owner belongs to the process; it survives Activity recreation. */
class PapoApplication : Application() {
    internal val updates: AppUpdates by lazy { AppUpdates(this) }
    internal val sdk: AppSdk by lazy { AppSdk(this) }
    internal val notifications: AppNotifications by lazy { AppNotifications(this, sdk) }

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

    // The message a tapped notification names, until the app opens it.
    private val mutableNotified = MutableStateFlow<NotifiedMessage?>(null)
    internal val notified: StateFlow<NotifiedMessage?> = mutableNotified.asStateFlow()

    internal fun offerNotified(message: NotifiedMessage) {
        mutableNotified.value = message
    }

    internal fun consumeNotified() {
        mutableNotified.value = null
    }

    override fun onCreate() {
        super.onCreate()
        AppLanguage.update(this)
        // Deliveries are shown whenever the process runs, not only while a screen is open.
        notifications.start()
        BackgroundSyncWorker.schedule(this)
    }
}
