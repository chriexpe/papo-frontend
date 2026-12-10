package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import com.papo.sdk.generated.FfiServerSetup

/**
 * Preserves the original setup entry without pretending that its owner sign-in was verified. The
 * SDK has atomic provision, but neither it nor Desktop has the separate verification step required
 * before this form may advance to the existing server-name screen.
 */
@Composable
internal fun SdkServerSetup(
    address: String,
    setup: FfiServerSetup,
    onBack: () -> Unit,
    onSwitch: () -> Unit,
    onRecovery: () -> Unit,
) {
    key(setup) {
        var registration by remember { mutableStateOf(false) }
        var error by remember { mutableStateOf("") }
        DisposableEffect(setup) {
            onDispose {
                setup.release()
                setup.close()
            }
        }
        AuthenticationForm(
            identity = setup,
            name = address,
            address = address,
            fields = SignInFields.ACCOUNT,
            busy = false,
            error = error,
            registration = registration,
            onRegistration = { registration = it },
            onBack = onBack,
            onSwitch = onSwitch,
            onRecovery = onRecovery,
            onSubmit = { _, _ -> error = ui(R.string.sdk_setup_owner_verification_unavailable) },
        )
    }
}
