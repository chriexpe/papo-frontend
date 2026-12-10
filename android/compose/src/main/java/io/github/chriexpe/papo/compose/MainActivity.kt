package io.github.chriexpe.papo.compose

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Android lifecycle and launch intents; the Application retains the single SDK owner. */
class MainActivity : ComponentActivity() {
    private val launchIntents: SdkLaunchIntents by viewModels()

    override fun attachBaseContext(base: android.content.Context) {
        super.attachBaseContext(AppLanguage.context(base))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        AppLanguage.update(this)
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (savedInstanceState == null) launchIntents.consume(intent)
        setContent { SdkApplicationSurface(launchIntents) }
    }

    override fun onStart() {
        super.onStart()
        val app = application as PapoApplication
        app.updates.check()
        lifecycleScope.launch {
            try {
                app.sdkMessageAlerts.await().refresh()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                // The production surface displays SDK readiness failure; resume is only a hint.
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        launchIntents.consume(intent)
    }
}
