package com.papo.sdk

import com.papo.sdk.generated.FfiWorkerFailure
import com.papo.sdk.generated.FfiWriterShutdown
import org.json.JSONArray
import org.json.JSONObject

/**
 * Sanitized persistence evidence, with worker-local identities rather than account IDs or paths.
 */
internal fun FfiWriterShutdown.diagnosticSnapshot(): JSONObject =
    JSONObject()
        .put("finished", finished)
        .put("deadline_reached", deadlineReached)
        .put(
            "unpersisted",
            JSONArray(
                unpersisted.map {
                    JSONObject()
                        .put("database_id", it.databaseId.toString())
                        .put("command_id", it.commandId.toString())
                        .put("disposition", it.disposition.name)
                }
            ),
        )
        .put(
            "failures",
            JSONArray(
                failures.map {
                    JSONObject()
                        .put("database_id", it.databaseId.toString())
                        .put("reason", it.reason.diagnosticSnapshot())
                }
            ),
        )

private fun FfiWorkerFailure.diagnosticSnapshot(): JSONObject {
    val kind =
        when (this) {
            FfiWorkerFailure.AdmissionClosed -> "admission_closed"
            FfiWorkerFailure.DatabaseClosed -> "database_closed"
            is FfiWorkerFailure.Sqlite -> "sqlite"
            FfiWorkerFailure.Initialization -> "initialization"
            is FfiWorkerFailure.NewerSchema -> "newer_schema"
            FfiWorkerFailure.IntegrityCheckFailed -> "integrity_check_failed"
            FfiWorkerFailure.RowLimit -> "row_limit"
            FfiWorkerFailure.TurnDeadline -> "turn_deadline"
            FfiWorkerFailure.ShutdownDeadline -> "shutdown_deadline"
            FfiWorkerFailure.TransactionRejected -> "transaction_rejected"
            FfiWorkerFailure.CallbackPanicked -> "callback_panicked"
            FfiWorkerFailure.WorkerStopped -> "worker_stopped"
            FfiWorkerFailure.RuntimeContext -> "runtime_context"
            FfiWorkerFailure.InvalidConfiguration -> "invalid_configuration"
            FfiWorkerFailure.AlreadyRegistered -> "already_registered"
            FfiWorkerFailure.System -> "system"
            FfiWorkerFailure.Unsupported -> "unsupported"
        }
    val result = JSONObject().put("kind", kind)
    when (this) {
        is FfiWorkerFailure.Sqlite -> result.put("extended_code", code ?: JSONObject.NULL)
        is FfiWorkerFailure.NewerSchema ->
            result.put("found", found.toLong()).put("supported", supported.toLong())
        else -> Unit
    }
    return result
}
