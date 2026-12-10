package com.papo.sdk

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import com.papo.sdk.generated.*
import kotlinx.coroutines.flow.Flow

sealed interface DirectMessageDelivery {
    data class Initial(val snapshot: FfiDirectMessageSnapshot) : DirectMessageDelivery

    data class Change(val update: FfiDirectMessageUpdate) : DirectMessageDelivery
}

/** Each observation captures exactly the supplied original sessions, never a native account map. */
fun directMessageDeliveries(sessions: List<FfiSession>): Flow<DirectMessageDelivery> =
    sdkObservation(
        open = { observeDirectMessages(sessions) },
        initial = { DirectMessageDelivery.Initial(it.snapshot()) },
        next = { it.next()?.let(DirectMessageDelivery::Change) },
        cancel = { it.cancel() },
    )

/** Mechanical application of shared activity order and account-scoped edits. */
class DirectMessageState : AutoCloseable {
    val rows = SdkList<FfiDirectMessageItem>()
    var version: ULong by mutableStateOf(0uL)
        private set

    var isClosed: Boolean by mutableStateOf(false)
        private set

    fun apply(delivery: DirectMessageDelivery) {
        if (isClosed) return
        Snapshot.withMutableSnapshot {
            when (delivery) {
                is DirectMessageDelivery.Initial -> {
                    rows.resetInSnapshot(delivery.snapshot.items)
                    version = delivery.snapshot.version
                }
                is DirectMessageDelivery.Change -> {
                    rows.applyInSnapshot(delivery.update.diffs, FfiDirectMessageDiff::asListEdit)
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
