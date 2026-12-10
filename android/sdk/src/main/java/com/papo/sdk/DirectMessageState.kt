package com.papo.sdk

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import com.papo.sdk.generated.FfiDirectMessageDiff
import com.papo.sdk.generated.FfiDirectMessageItem
import com.papo.sdk.generated.FfiDirectMessageSnapshot
import com.papo.sdk.generated.FfiDirectMessageUpdate
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.generated.observeDirectMessages
import kotlinx.coroutines.flow.Flow

sealed interface DirectMessageDelivery {
    data class Initial(val snapshot: FfiDirectMessageSnapshot) : DirectMessageDelivery

    data class Change(val update: FfiDirectMessageUpdate) : DirectMessageDelivery
}

/**
 * The SDK's direct conversations of exactly these sessions, newest activity first. Recreate the
 * observation when the set of sessions changes; rows keep their original account identity.
 */
fun directMessageDeliveries(sessions: List<FfiSession>): Flow<DirectMessageDelivery> =
    sdkObservation(
        open = { observeDirectMessages(sessions) },
        initial = { DirectMessageDelivery.Initial(it.snapshot()) },
        next = { it.next()?.let(DirectMessageDelivery::Change) },
        cancel = { it.cancel() },
    )

/**
 * Main-owner Compose image of one direct-conversation observation. SDK order is kept; unchanged
 * rows keep their Kotlin identity. A different session set gets a fresh State.
 */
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
