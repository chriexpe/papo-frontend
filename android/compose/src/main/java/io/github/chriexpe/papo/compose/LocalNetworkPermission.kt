package io.github.chriexpe.papo.compose

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.platform.LocalContext
import java.net.URI

/** SDK 37 protects LAN servers too; public-server connections do not need this permission. */
internal fun localServer(url: String): Boolean {
    if (Build.VERSION.SDK_INT < 37) return false
    val host =
        runCatching { URI(url).host?.lowercase()?.removeSurrounding("[", "]") }.getOrNull()
            ?: return false
    val first = host.substringBefore('.').toIntOrNull()
    val second = host.substringAfter('.').substringBefore('.').toIntOrNull()
    return host == "localhost" ||
        host.endsWith(".local") ||
        host.endsWith(".lan") ||
        first == 10 ||
        first == 127 ||
        (first == 192 && second == 168) ||
        (first == 172 && second in 16..31) ||
        (first == 169 && second == 254) ||
        host == "::1" ||
        host.startsWith("fc") && host.contains(':') ||
        host.startsWith("fd") && host.contains(':') ||
        host.startsWith("fe80:")
}

@Composable
internal fun LocalNetworkPermission(
    addresses: List<String>,
    onAllowed: () -> Unit,
    onDenied: () -> Unit,
) {
    val context = LocalContext.current
    var asked by rememberSaveable { mutableStateOf(false) }
    val launcher =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed ->
            if (allowed) onAllowed() else onDenied()
        }
    val required = addresses.any(::localServer)
    LaunchedEffect(required) {
        if (
            required &&
                !asked &&
                context.checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) !=
                    PackageManager.PERMISSION_GRANTED
        ) {
            asked = true
            launcher.launch(Manifest.permission.ACCESS_LOCAL_NETWORK)
        }
    }
}

/**
 * Asks for local-network access before the first request to a LAN address, so adding such a server
 * does not wait out a refused connection. Public addresses and an existing grant proceed at once; a
 * refusal does not proceed.
 */
@Composable
internal fun rememberLocalNetworkRequest(
    onDenied: () -> Unit
): (address: String, proceed: () -> Unit) -> Unit {
    val context = LocalContext.current
    var pending by remember { mutableStateOf<(() -> Unit)?>(null) }
    val launcher =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed ->
            val proceed = pending
            pending = null
            if (allowed) proceed?.invoke() else onDenied()
        }
    return { address, proceed ->
        if (
            localServer(address) &&
                context.checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) !=
                    PackageManager.PERMISSION_GRANTED
        ) {
            pending = proceed
            launcher.launch(Manifest.permission.ACCESS_LOCAL_NETWORK)
        } else proceed()
    }
}
