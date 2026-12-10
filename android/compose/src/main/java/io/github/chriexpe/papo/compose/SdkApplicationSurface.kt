package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.papo.sdk.AndroidSdkClient
import kotlinx.coroutines.CancellationException

/** Readiness of the one process owner, followed by the real production SDK graph. */
@Composable
internal fun SdkApplicationSurface(intents: SdkLaunchIntents) {
    val context = LocalContext.current
    val application = context.applicationContext as PapoApplication
    val preferences =
        remember(application) {
            ClientPreferences(application.getSharedPreferences(SDK_NATIVE_PREFERENCES, 0))
        }
    DisposableEffect(preferences) { onDispose { preferences.close() } }
    val configuration = LocalConfiguration.current
    LaunchedEffect(configuration) { AppLanguage.update(context) }
    var sdk by remember(application) { mutableStateOf<AndroidSdkClient?>(null) }
    var alerts by remember(application) { mutableStateOf<SdkMessageAlerts?>(null) }
    var failure by remember(application) { mutableStateOf<String?>(null) }
    LaunchedEffect(application) {
        try {
            sdk = application.sdk.await()
            alerts = application.sdkMessageAlerts.await().also { it.start() }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            failure = accountFailureMessage(error)
        }
    }
    SdkNativeAppTheme(preferences, application.updates) {
        CompositionLocalProvider(LocalSdkMessageAlerts provides alerts) {
            ExternalLinkHost(intents::offerRecovery) {
                val original = sdk
                when {
                    failure != null ->
                        Box(Modifier.fillMaxSize().padding(24.dp), Alignment.Center) {
                            SettingsError(checkNotNull(failure))
                        }
                    original != null && alerts != null -> SdkApplicationGraph(original, intents)
                    else ->
                        Box(Modifier.fillMaxSize(), Alignment.Center) {
                            CircularProgressIndicator()
                        }
                }
            }
        }
    }
}
