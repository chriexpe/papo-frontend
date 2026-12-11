package com.papo.sdk

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import com.papo.sdk.generated.FfiProfileDiff
import com.papo.sdk.generated.FfiProfileItem
import com.papo.sdk.generated.FfiProfileSnapshot
import com.papo.sdk.generated.FfiProfileUpdate
import com.papo.sdk.generated.FfiSession
import kotlinx.coroutines.flow.Flow

sealed interface ProfileDelivery {
    data class Initial(val snapshot: FfiProfileSnapshot) : ProfileDelivery

    data class Change(val update: FfiProfileUpdate) : ProfileDelivery
}

fun FfiSession.profileDeliveries(): Flow<ProfileDelivery> =
    sdkObservation(
        open = { observeProfiles() },
        initial = { ProfileDelivery.Initial(it.snapshot()) },
        next = { it.next()?.let(ProfileDelivery::Change) },
        cancel = { it.cancel() },
    )

/**
 * The account's member profiles (description, status, typing phrase, member since) as the SDK
 * publishes them. This main-owner State belongs to one exact session and is never rebound.
 */
class ProfileState : AutoCloseable {
    val rows = SdkList<FfiProfileItem>()
    var version: ULong by mutableStateOf(0uL)
        private set

    var generation: ULong by mutableStateOf(0uL)
        private set

    var isClosed: Boolean by mutableStateOf(false)
        private set

    fun apply(delivery: ProfileDelivery) {
        if (isClosed) return
        Snapshot.withMutableSnapshot {
            when (delivery) {
                is ProfileDelivery.Initial -> {
                    rows.resetInSnapshot(delivery.snapshot.items)
                    version = delivery.snapshot.version
                    generation = delivery.snapshot.generation
                }
                is ProfileDelivery.Change -> {
                    rows.applyInSnapshot(delivery.update.diffs, FfiProfileDiff::asListEdit)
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
