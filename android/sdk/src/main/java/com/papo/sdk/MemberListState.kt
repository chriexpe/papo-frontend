package com.papo.sdk

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import com.papo.sdk.generated.FfiMemberDiff
import com.papo.sdk.generated.FfiMemberItem
import com.papo.sdk.generated.FfiMemberSnapshot
import com.papo.sdk.generated.FfiMemberUpdate
import com.papo.sdk.generated.FfiSession
import kotlinx.coroutines.flow.Flow

sealed interface MemberListDelivery {
    data class Initial(val snapshot: FfiMemberSnapshot) : MemberListDelivery

    data class Change(val update: FfiMemberUpdate) : MemberListDelivery
}

/** The server's whole roster as the SDK keeps it, banned people included (with their flag). */
fun FfiSession.rosterDeliveries(): Flow<MemberListDelivery> =
    sdkObservation(
        open = { observeMembers() },
        initial = { MemberListDelivery.Initial(it.snapshot()) },
        next = { it.next()?.let(MemberListDelivery::Change) },
        cancel = { it.cancel() },
    )

fun FfiSession.blockDeliveries(): Flow<MemberListDelivery> =
    sdkObservation(
        open = { observeBlocks() },
        initial = { MemberListDelivery.Initial(it.snapshot()) },
        next = { it.next()?.let(MemberListDelivery::Change) },
        cancel = { it.cancel() },
    )

/**
 * A plain member list the SDK publishes (the roster or the account's blocked people), in the SDK's
 * order. This main-owner State belongs to one exact session and is never rebound to its
 * replacement.
 */
class MemberListState : AutoCloseable {
    val rows = SdkList<FfiMemberItem>()
    var version: ULong by mutableStateOf(0uL)
        private set

    var generation: ULong by mutableStateOf(0uL)
        private set

    var isClosed: Boolean by mutableStateOf(false)
        private set

    fun apply(delivery: MemberListDelivery) {
        if (isClosed) return
        Snapshot.withMutableSnapshot {
            when (delivery) {
                is MemberListDelivery.Initial -> {
                    rows.resetInSnapshot(delivery.snapshot.items)
                    version = delivery.snapshot.version
                    generation = delivery.snapshot.generation
                }
                is MemberListDelivery.Change -> {
                    rows.applyInSnapshot(delivery.update.diffs, FfiMemberDiff::asListEdit)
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
