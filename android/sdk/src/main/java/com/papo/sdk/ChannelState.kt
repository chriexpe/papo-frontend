package com.papo.sdk

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import com.papo.sdk.generated.FfiChannelDiff
import com.papo.sdk.generated.FfiChannelItem
import com.papo.sdk.generated.FfiChannelSnapshot
import com.papo.sdk.generated.FfiChannelUpdate
import com.papo.sdk.generated.FfiSession
import kotlinx.coroutines.flow.Flow

sealed interface ChannelDelivery {
    data class Initial(val snapshot: FfiChannelSnapshot) : ChannelDelivery

    data class Change(val update: FfiChannelUpdate) : ChannelDelivery
}

fun FfiSession.channelDeliveries(): Flow<ChannelDelivery> =
    sdkObservation(
        open = { observeChannels() },
        initial = { ChannelDelivery.Initial(it.snapshot()) },
        next = { it.next()?.let(ChannelDelivery::Change) },
        cancel = { it.cancel() },
    )

/**
 * SDK order and badge evidence are transferred unchanged; no Kotlin permission/read calculation.
 * This main-owner State belongs to one exact session and is never rebound to its replacement.
 */
class ChannelState : AutoCloseable {
    val rows = SdkList<FfiChannelItem>()
    var version: ULong by mutableStateOf(0uL)
        private set

    var generation: ULong by mutableStateOf(0uL)
        private set

    var isClosed: Boolean by mutableStateOf(false)
        private set

    fun apply(delivery: ChannelDelivery) {
        if (isClosed) return
        Snapshot.withMutableSnapshot {
            when (delivery) {
                is ChannelDelivery.Initial -> {
                    rows.resetInSnapshot(delivery.snapshot.items)
                    version = delivery.snapshot.version
                    generation = delivery.snapshot.generation
                }
                is ChannelDelivery.Change -> {
                    rows.applyInSnapshot(delivery.update.diffs, FfiChannelDiff::asListEdit)
                    version = delivery.update.version
                    generation = delivery.update.generation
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
