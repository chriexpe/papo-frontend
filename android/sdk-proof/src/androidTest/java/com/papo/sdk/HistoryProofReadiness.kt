package com.papo.sdk

import com.papo.sdk.generated.FfiSession
import kotlinx.coroutines.delay
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Fixture setup for proofs that need initial history overlap to finish before their scenario
 * starts.
 *
 * This matches the core test fixture's caught_up barrier. It is not a permission grant or a
 * production readiness coordinator: a later timeline open still preserves every typed refusal.
 * Production consumers observe their original session's resource/connection changes through
 * observeCapabilities and retain Unverified/AccessUnknown until new evidence permits another open.
 */
internal suspend fun ProductionProofScope.awaitInitialHistoryCatchup(
    session: FfiSession,
    phase: String,
): ULong {
    var generation = session.generation()
    var caughtUp = 0uL
    val ready =
        withTimeoutOrNull(10000) {
            var completed: ULong? = null
            while (completed == null) {
                proof.waitOnline(session)
                generation = session.generation()
                caughtUp = session.historyDiagnostics().work.catchupGeneration
                if (session.isClosed()) {
                    throw AssertionError("$phase: original session closed during fixture setup")
                }
                if (generation == session.generation() && caughtUp >= generation) {
                    completed = generation
                } else {
                    // The SDK owns this counter; sampling never advances or recreates its work.
                    delay(10)
                }
            }
            completed
        }
    return ready
        ?: throw AssertionError(
            "$phase: initial history catch-up did not finish within 10s " +
                "(generation=$generation, caughtUp=$caughtUp, closed=${session.isClosed()})"
        )
}
