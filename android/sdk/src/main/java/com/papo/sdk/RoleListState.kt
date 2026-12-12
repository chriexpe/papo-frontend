package com.papo.sdk

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import com.papo.sdk.generated.FfiRoleDiff
import com.papo.sdk.generated.FfiRoleLabel
import com.papo.sdk.generated.FfiRoleSnapshot
import com.papo.sdk.generated.FfiRoleUpdate
import com.papo.sdk.generated.FfiSession
import kotlinx.coroutines.flow.Flow

sealed interface RoleListDelivery {
    data class Initial(val snapshot: FfiRoleSnapshot) : RoleListDelivery

    data class Change(val update: FfiRoleUpdate) : RoleListDelivery
}

fun FfiSession.roleDeliveries(): Flow<RoleListDelivery> =
    sdkObservation(
        open = { observeRoles() },
        initial = { RoleListDelivery.Initial(it.snapshot()) },
        next = { it.next()?.let(RoleListDelivery::Change) },
        cancel = { it.cancel() },
    )

/**
 * The server's roles as the SDK publishes them, in the SDK's order. The subscription's snapshot is
 * its first image only; later changes arrive as edits. This main-owner State belongs to one exact
 * session and is never rebound to its replacement.
 */
class RoleListState : AutoCloseable {
    val rows = SdkList<FfiRoleLabel>()
    var version: ULong by mutableStateOf(0uL)
        private set

    var isClosed: Boolean by mutableStateOf(false)
        private set

    fun apply(delivery: RoleListDelivery) {
        if (isClosed) return
        Snapshot.withMutableSnapshot {
            when (delivery) {
                is RoleListDelivery.Initial -> {
                    rows.resetInSnapshot(delivery.snapshot.items)
                    version = delivery.snapshot.version
                }
                is RoleListDelivery.Change -> {
                    rows.applyInSnapshot(delivery.update.diffs, FfiRoleDiff::asListEdit)
                    version = delivery.update.version
                }
            }
        }
    }

    override fun close() {
        if (isClosed) return
        Snapshot.withMutableSnapshot {
            rows.resetInSnapshot(emptyList())
            isClosed = true
        }
    }
}
