package io.github.chriexpe.papo.compose

import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.generated.*
import kotlinx.coroutines.launch

/** Native reachability/resume hints only. SDK sessions retain every retry timer and socket. */
@Composable
internal fun SdkConnectivity(
    client: FfiClient,
    accounts: List<FfiSavedAccount>,
    onFailure: (Exception) -> Unit,
) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current
    val scope = rememberCoroutineScope()
    val alerts = LocalSdkMessageAlerts.current
    val currentAccounts by rememberUpdatedState(accounts)
    val failed by rememberUpdatedState(onFailure)
    DisposableEffect(client, context, lifecycle, alerts) {
        val connectivity = context.getSystemService(ConnectivityManager::class.java)
        var previous = networkHint(connectivity)
        fun hint() = sdkReconnectAccounts(client, currentAccounts, failed)
        fun changed() {
            scope.launch {
                val next = networkHint(connectivity)
                val regained =
                    next.internet &&
                        (!previous.internet ||
                            next.handle != previous.handle ||
                            next.validated && !previous.validated)
                previous = next
                if (regained) hint()
            }
        }
        val callback =
            object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) = changed()

                override fun onCapabilitiesChanged(
                    network: Network,
                    capabilities: NetworkCapabilities,
                ) = changed()

                override fun onLost(network: Network) = changed()
            }
        var registered = false
        try {
            connectivity.registerDefaultNetworkCallback(callback)
            registered = true
        } catch (_: SecurityException) {
            // The existing Android permission flow supplies a fresh hint when access is granted.
        }
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                hint()
                alerts?.refresh()
            }
        }
        lifecycle.lifecycle.addObserver(observer)
        onDispose {
            lifecycle.lifecycle.removeObserver(observer)
            if (registered) connectivity.unregisterNetworkCallback(callback)
        }
    }
}

/** Desktop reconnect_hints uses the same account-scoped SDK hint for saved restoring accounts. */
internal fun sdkReconnectAccounts(
    client: FfiClient,
    accounts: List<FfiSavedAccount>,
    onFailure: (Exception) -> Unit = {},
) {
    for (account in accounts) {
        try {
            client.reconnectAccount(account.id)
        } catch (_: FfiException.Unverified) {
            // Signed-out accounts do not acquire a session from a connectivity event.
        } catch (_: FfiException.NotFound) {
            // A concurrently removed row has no reconnect target.
        } catch (_: FfiException.Closed) {
            // Closing the original client cannot reconnect another one.
        } catch (failure: Exception) {
            onFailure(failure)
        }
    }
}

private data class NetworkHint(val handle: Long?, val internet: Boolean, val validated: Boolean)

private fun networkHint(connectivity: ConnectivityManager): NetworkHint {
    val network = connectivity.activeNetwork
    val capabilities = network?.let(connectivity::getNetworkCapabilities)
    return NetworkHint(
        network?.networkHandle,
        capabilities?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true,
        capabilities?.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) == true,
    )
}
