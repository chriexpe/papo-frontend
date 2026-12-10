package io.github.chriexpe.papo.compose

import android.content.Context
import androidx.work.Worker
import androidx.work.WorkerParameters

/** Persisted legacy jobs finish without opening a client while application startup cancels them. */
class MessageReconcileWorker(context: Context, parameters: WorkerParameters) :
    Worker(context, parameters) {
    override fun doWork(): Result = Result.success()
}
