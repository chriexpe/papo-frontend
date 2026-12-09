package com.papo.sdk

import com.papo.sdk.generated.FfiPushCleanupFailure
import com.papo.sdk.generated.FfiServerListSnapshot
import com.papo.sdk.generated.FfiSession
import kotlinx.coroutines.withTimeout

/** Fresh authoritative registry evidence; this does not resume or retry any cleanup. */
internal fun ProductionProofScope.removalProofSnapshot(): FfiServerListSnapshot {
    val observer = client.observeServers()
    return try {
        observer.snapshot()
    } finally {
        observer.cancel()
        observer.close()
    }
}

/** Sanitized failure evidence, excluding account identifiers, endpoint URLs and secrets. */
internal fun FfiServerListSnapshot.removalProofDescription(phase: String): String =
    "$phase: servers=${servers.size}, accounts=${accounts.size}, jobs=" +
        removals.joinToString(prefix = "[", postfix = "]") { job ->
            val remote =
                when (val failure = job.pushFailure) {
                    is FfiPushCleanupFailure.Rejected -> "Rejected(${failure.status})"
                    null -> "none"
                    else -> failure.javaClass.simpleName
                }
            "id=${job.id}/mode=${job.mode}/step=${job.step}/failure=${job.failure}" +
                "/push=${job.push}/pushFailure=$remote"
        }

/** Preserve the exact failure and original owner; diagnostics never repeat an operation. */
internal suspend fun <Value> ProductionProofScope.removalProofPhase(
    phase: String,
    session: FfiSession,
    action: suspend () -> Value,
): Value {
    val prepared = session.generation()
    try {
        return action()
    } catch (failure: Throwable) {
        val registry = runCatching {
            removalProofSnapshot().removalProofDescription(phase)
        }
            .getOrDefault("$phase: registry unavailable")
        val current = runCatching { session.generation() }.getOrNull()
        val closed = runCatching { session.isClosed() }.getOrNull()
        val connection = runCatching {
            val observer = session.observeConnection()
            try {
                withTimeout(1000) {
                    observer.next()?.let { "${it.generation}/${it.state}" } ?: "closed"
                }
            } finally {
                observer.cancel()
                observer.close()
            }
        }
            .getOrDefault("unavailable")
        failure.addSuppressed(
            AssertionError(
                "$registry; prepared=$prepared/current=$current/closed=$closed" +
                    "/connection=$connection"
            )
        )
        throw failure
    }
}
