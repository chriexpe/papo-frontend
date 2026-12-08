package com.papo.sdk

import com.papo.sdk.generated.FfiChannelItem
import com.papo.sdk.generated.FfiMemberItem
import com.papo.sdk.generated.FfiSession
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout

/** Await actual projection evidence; Online alone does not promise every metadata resource. */
internal suspend fun ProductionProofScope.proofMembers(session: FfiSession): List<FfiMemberItem> {
    val observer = own(session.observeMembers()) { it.cancel() }
    val rows = SdkList<FfiMemberItem>()
    try {
        withContext(Dispatchers.Main) { rows.reset(observer.snapshot().items) }
        withTimeout(10000) {
            while (rows.items.none { it.username == "member-00000" }) {
                val update = checkNotNull(observer.next())
                withContext(Dispatchers.Main) { rows.apply(update.diffs) { it.asListEdit() } }
            }
        }
        return rows.items.toList()
    } finally {
        retire(observer)
    }
}

/** The fixture knows exact channel IDs; production ordering and category facts remain SDK data. */
internal suspend fun ProductionProofScope.proofChannels(
    session: FfiSession,
    expectedId: String,
): List<FfiChannelItem> {
    val observer = own(session.observeChannels()) { it.cancel() }
    val rows = SdkList<FfiChannelItem>()
    try {
        withContext(Dispatchers.Main) { rows.reset(observer.snapshot().items) }
        withTimeout(10000) {
            while (rows.items.none { it.id == expectedId }) {
                val update = checkNotNull(observer.next())
                withContext(Dispatchers.Main) { rows.apply(update.diffs) { it.asListEdit() } }
            }
        }
        return rows.items.toList()
    } finally {
        retire(observer)
    }
}
