package io.github.chriexpe.papo.compose

import android.content.Intent
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel

/** Pending Android navigation only; exact posted capabilities and recovery text stay in memory. */
internal class SdkLaunchIntents : ViewModel() {
    // This native action serial survives Activity recreation with retained social request owners.
    private var interaction by mutableLongStateOf(0L)

    fun beginInteraction(): Long = ++interaction

    fun isCurrentInteraction(original: Long): Boolean = interaction == original

    var notification by mutableStateOf<SdkNotificationIntent?>(null)
        private set

    var recovery by mutableStateOf<String?>(null)
        private set

    fun consume(intent: Intent?) {
        consumeSdkNotificationIntent(intent)?.let { next ->
            (notification as? SdkNotificationIntent.Posted)?.action?.close()
            notification = next
        }
        val raw = intent?.dataString ?: return
        if (isRecoveryIntent(raw)) {
            recovery = raw
            intent.data = null
        }
    }

    fun offerRecovery(raw: String) {
        recovery = raw
    }

    fun handledNotification(original: SdkNotificationIntent?) {
        // The shell consumes and closes the captured action before acknowledging native handling.
        if (notification === original) notification = null
    }

    fun handledRecovery(original: String?) {
        if (recovery == original) recovery = null
    }

    override fun onCleared() {
        (notification as? SdkNotificationIntent.Posted)?.action?.close()
        notification = null
        recovery = null
    }
}
