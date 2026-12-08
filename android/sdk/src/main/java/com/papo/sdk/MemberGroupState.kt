package com.papo.sdk

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import com.papo.sdk.generated.FfiListedMember
import com.papo.sdk.generated.FfiListedMemberDiff
import com.papo.sdk.generated.FfiMemberGroupKind
import com.papo.sdk.generated.FfiMemberGroupSnapshot
import com.papo.sdk.generated.FfiMemberGroupUpdate
import com.papo.sdk.generated.FfiSession
import kotlinx.coroutines.flow.Flow

sealed interface MemberGroupDelivery {
    data class Initial(val snapshot: FfiMemberGroupSnapshot) : MemberGroupDelivery

    data class Change(val update: FfiMemberGroupUpdate) : MemberGroupDelivery
}

fun FfiSession.memberGroupDeliveries(): Flow<MemberGroupDelivery> =
    sdkObservation(
        open = { observeMemberGroups() },
        initial = { MemberGroupDelivery.Initial(it.snapshot()) },
        next = { it.next()?.let(MemberGroupDelivery::Change) },
        cancel = { it.cancel() },
    )

/** Presence transitions apply the SDK's three list deltas together, retaining every unaffected row. */
class MemberGroupState {
    val unsorted = SdkList<FfiListedMember>()
    val online = SdkList<FfiListedMember>()
    val offline = SdkList<FfiListedMember>()
    var kind: FfiMemberGroupKind by mutableStateOf(FfiMemberGroupKind.LOADING)
        private set

    var version: ULong by mutableStateOf(0uL)
        private set

    var generation: ULong by mutableStateOf(0uL)
        private set

    fun apply(delivery: MemberGroupDelivery) {
        Snapshot.withMutableSnapshot {
            when (delivery) {
                is MemberGroupDelivery.Initial -> {
                    val snapshot = delivery.snapshot
                    unsorted.resetInSnapshot(snapshot.unsorted)
                    online.resetInSnapshot(snapshot.online)
                    offline.resetInSnapshot(snapshot.offline)
                    kind = snapshot.kind
                    version = snapshot.version
                    generation = snapshot.generation
                }
                is MemberGroupDelivery.Change -> {
                    val update = delivery.update
                    unsorted.applyInSnapshot(update.unsorted, FfiListedMemberDiff::asListEdit)
                    online.applyInSnapshot(update.online, FfiListedMemberDiff::asListEdit)
                    offline.applyInSnapshot(update.offline, FfiListedMemberDiff::asListEdit)
                    kind = update.kind
                    version = update.version
                    generation = update.generation
                }
            }
        }
    }
}
