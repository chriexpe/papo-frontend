package com.papo.sdk

import com.papo.sdk.generated.FfiSession
import com.papo.sdk.generated.FfiSessionBadgeSnapshot
import kotlinx.coroutines.flow.Flow

/**
 * Transfers the existing account-owned SDK badge image without deriving counts from native rows.
 */
fun FfiSession.badgeSnapshots(): Flow<FfiSessionBadgeSnapshot> =
    sdkObservation(
        open = { observeBadges() },
        next = { it.next() },
        cancel = { it.cancel() },
    )
