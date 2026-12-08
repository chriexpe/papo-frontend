package com.papo.sdk

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import com.papo.sdk.generated.FfiAccountDiff
import com.papo.sdk.generated.FfiClient
import com.papo.sdk.generated.FfiRemovalDiff
import com.papo.sdk.generated.FfiRemovalJob
import com.papo.sdk.generated.FfiSavedAccount
import com.papo.sdk.generated.FfiSavedServer
import com.papo.sdk.generated.FfiServerDiff
import com.papo.sdk.generated.FfiServerListSnapshot
import com.papo.sdk.generated.FfiServerListUpdate
import kotlinx.coroutines.flow.Flow

sealed interface ServerListDelivery {
    data class Initial(val snapshot: FfiServerListSnapshot) : ServerListDelivery

    data class Change(val update: FfiServerListUpdate) : ServerListDelivery
}

fun FfiClient.serverListDeliveries(): Flow<ServerListDelivery> =
    sdkObservation(
        open = { observeServers() },
        initial = { ServerListDelivery.Initial(it.snapshot()) },
        next = { it.next()?.let(ServerListDelivery::Change) },
        cancel = { it.cancel() },
    )

/**
 * One main-owner Compose image of one SDK client's registry. Account restoration never blocks this
 * local list. A replacement client gets a fresh State after the original collection is retired.
 */
class ServerListState : AutoCloseable {
    val servers = SdkList<FfiSavedServer>()
    val accounts = SdkList<FfiSavedAccount>()
    val removals = SdkList<FfiRemovalJob>()
    var version: ULong by mutableStateOf(0uL)
        private set

    var isClosed: Boolean by mutableStateOf(false)
        private set

    fun apply(delivery: ServerListDelivery) {
        if (isClosed) return
        Snapshot.withMutableSnapshot {
            when (delivery) {
                is ServerListDelivery.Initial -> {
                    servers.resetInSnapshot(delivery.snapshot.servers)
                    accounts.resetInSnapshot(delivery.snapshot.accounts)
                    removals.resetInSnapshot(delivery.snapshot.removals)
                    version = delivery.snapshot.version
                }
                is ServerListDelivery.Change -> {
                    servers.applyInSnapshot(delivery.update.servers, FfiServerDiff::asListEdit)
                    accounts.applyInSnapshot(delivery.update.accounts, FfiAccountDiff::asListEdit)
                    removals.applyInSnapshot(delivery.update.removals, FfiRemovalDiff::asListEdit)
                    version = delivery.update.version
                }
            }
        }
    }

    override fun close() {
        if (isClosed) return
        Snapshot.withMutableSnapshot {
            servers.resetInSnapshot(emptyList())
            accounts.resetInSnapshot(emptyList())
            removals.resetInSnapshot(emptyList())
            isClosed = true
        }
    }
}
