package com.papo.sdk

import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import com.papo.sdk.generated.FfiAccountNotificationEvent
import com.papo.sdk.generated.FfiClient
import com.papo.sdk.generated.FfiNotificationDelivery
import com.papo.sdk.generated.FfiNotificationStatus
import com.papo.sdk.generated.FfiNotifications
import com.papo.sdk.generated.FfiSession
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch

/** Producer health is independent of canonical history, reading and the account's connection. */
fun FfiNotifications.statuses(): Flow<FfiNotificationStatus> =
    sdkObservation(
        open = { observeStatus() },
        next = { it.next() },
        cancel = { it.cancel() },
    )

/** Unknown account switches remain distinct from stream closure and disabled delivery. */
fun FfiNotifications.accountPolicies(): Flow<FfiAccountNotificationEvent> =
    sdkObservation(
        open = { observeAccountSettings() },
        next = { it.next() },
        cancel = { it.cancel() },
    )

/**
 * One native presentation consumer of already SDK-claimed deliveries. This flow never broadcasts or
 * persists a second claim ledger. Validate the held target immediately before OS presentation.
 * Availability of this adapter does not enable production SDK push; that still requires R5.
 */
fun FfiSession.notificationDeliveries(): Flow<FfiNotificationDelivery> =
    sdkObservation(
        open = { notifications() },
        next = { it.nextDelivery() },
        cancel = { it.release() },
    )

/**
 * Holds the shared SDK's interactive guard for a foreground owner. The SDK preempts background
 * work; Android owns which lifecycle is interactive. No separate transport or account readiness
 * gate.
 *
 * If the guard cannot be taken (the client shut down, or its wrapper is closed), holding ends and
 * the failure goes to onFailure instead of crashing the process at the next lifecycle start.
 */
fun FfiClient.holdInteractiveWhileActive(
    owner: LifecycleOwner,
    minimumState: Lifecycle.State = Lifecycle.State.STARTED,
    onFailure: (Exception) -> Unit,
): Job =
    owner.lifecycleScope.launch(Dispatchers.Main.immediate) {
        endOnFailure(onFailure) {
            owner.repeatOnLifecycle(minimumState) {
                val guard = interactiveSync()
                try {
                    awaitCancellation()
                } finally {
                    guard.release()
                    guard.close()
                }
            }
        }
    }
