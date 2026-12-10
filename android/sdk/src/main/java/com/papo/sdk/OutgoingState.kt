package com.papo.sdk

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import com.papo.sdk.generated.FfiAccountId
import com.papo.sdk.generated.FfiOperation
import com.papo.sdk.generated.FfiOutgoing
import com.papo.sdk.generated.FfiOutgoingDiff
import com.papo.sdk.generated.FfiOutgoingFault
import com.papo.sdk.generated.FfiOutgoingSnapshot
import com.papo.sdk.generated.FfiOutgoingUpdate
import com.papo.sdk.generated.FfiUploadProgress
import kotlinx.coroutines.flow.Flow

sealed interface OutgoingDelivery {
    data class Initial(val snapshot: FfiOutgoingSnapshot) : OutgoingDelivery

    data class Change(val update: FfiOutgoingUpdate) : OutgoingDelivery
}

/**
 * Upload progress crosses as a small overlay; unchanged message/attachment payloads stay in Rust.
 */
fun FfiOutgoing.deliveries(): Flow<OutgoingDelivery> =
    sdkObservation(
        open = { observeChanges() },
        initial = { OutgoingDelivery.Initial(it.snapshot()) },
        next = { it.next()?.let(OutgoingDelivery::Change) },
        cancel = { it.cancel() },
    )

/**
 * One main-owner projection of SDK admission/recovery facts, with no retry or durability policy.
 * Create a fresh instance for each exact outgoing service; close it when that UI owner retires. Row
 * attachment metadata owns no staging/preparation pins. Acquire a command or preview capability
 * explicitly from the original outgoing service while its operation is still available.
 */
class OutgoingState : AutoCloseable {
    val operations = SdkList<FfiOperation>()
    var account: FfiAccountId? by mutableStateOf(null)
        private set

    var version: ULong by mutableStateOf(0uL)
        private set

    /**
     * Last SDK publication that changed an operation; progress alone does not rebuild row menus.
     */
    var contentVersion: ULong by mutableStateOf(0uL)
        private set

    var uploadProgress: FfiUploadProgress? by mutableStateOf(null)
        private set

    var fault: FfiOutgoingFault? by mutableStateOf(null)
        private set

    var isClosed: Boolean by mutableStateOf(false)
        private set

    fun apply(delivery: OutgoingDelivery) {
        if (isClosed) return
        Snapshot.withMutableSnapshot {
            when (delivery) {
                is OutgoingDelivery.Initial -> {
                    operations.resetInSnapshot(delivery.snapshot.operations)
                    account = delivery.snapshot.account
                    version = delivery.snapshot.version
                    contentVersion = delivery.snapshot.version
                    uploadProgress = delivery.snapshot.uploadProgress
                    fault = delivery.snapshot.fault
                }
                is OutgoingDelivery.Change -> {
                    operations.applyInSnapshot(delivery.update.diffs, FfiOutgoingDiff::asListEdit)
                    account = delivery.update.account
                    version = delivery.update.version
                    if (delivery.update.diffs.isNotEmpty()) contentVersion = delivery.update.version
                    uploadProgress = delivery.update.uploadProgress
                    fault = delivery.update.fault
                }
            }
        }
    }

    /** Main-owner retirement; late deliveries cannot repopulate a replaced screen. */
    override fun close() {
        if (isClosed) return
        Snapshot.withMutableSnapshot {
            operations.resetInSnapshot(emptyList())
            account = null
            uploadProgress = null
            fault = null
            isClosed = true
        }
    }
}

fun FfiOutgoingDiff.asListEdit(): SdkListEdit<FfiOperation> =
    when (this) {
        is FfiOutgoingDiff.Append -> SdkListEdit.Append(values)
        FfiOutgoingDiff.Clear -> SdkListEdit.Clear
        is FfiOutgoingDiff.PushFront -> SdkListEdit.PushFront(value)
        is FfiOutgoingDiff.PushBack -> SdkListEdit.PushBack(value)
        FfiOutgoingDiff.PopFront -> SdkListEdit.PopFront
        FfiOutgoingDiff.PopBack -> SdkListEdit.PopBack
        is FfiOutgoingDiff.Insert -> SdkListEdit.Insert(index, value)
        is FfiOutgoingDiff.Set -> SdkListEdit.Set(index, value)
        is FfiOutgoingDiff.Remove -> SdkListEdit.Remove(index)
        is FfiOutgoingDiff.Truncate -> SdkListEdit.Truncate(length)
        is FfiOutgoingDiff.Reset -> SdkListEdit.Reset(values)
    }
