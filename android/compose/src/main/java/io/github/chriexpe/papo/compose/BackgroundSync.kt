package io.github.chriexpe.papo.compose

import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import com.papo.sdk.generated.FfiBackgroundCancellation
import com.papo.sdk.generated.FfiBackgroundOutcome
import java.util.concurrent.TimeUnit
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull

/** The one periodic job's name. */
private const val WORK_NAME = "papo-background-sync"

/** How often Android is asked to run it: its shortest period. */
private const val PERIOD_MINUTES = 15L

/** How long the SDK profile may take to open in a cold process. */
private const val OPEN_TIMEOUT_MS = 60_000L

/** The SDK's deadline for one run, well inside WorkManager's ten minutes. */
private const val SYNC_DEADLINE_MS = 5L * 60_000

/** The previous client's per-server jobs; their worker only cancels them. */
private const val LEGACY_TAG = "compose-reconcile"

/**
 * Periodic catch-up while the app isn't open (push is behind its activation gate): WorkManager runs
 * the SDK's bounded `backgroundSync` for every signed-in account, and the deliveries it claimed are
 * shown like live ones. Which messages notify and the claim that each is told once stay the SDK's;
 * Android owns only when it runs. An open app holds the SDK's interactive guard, which preempts
 * this.
 */
class BackgroundSyncWorker(context: Context, parameters: WorkerParameters) :
    CoroutineWorker(context, parameters) {
    override suspend fun doWork(): Result {
        val application = applicationContext as PapoApplication
        val ready =
            withTimeoutOrNull(OPEN_TIMEOUT_MS) {
                application.sdk.opening.first { it !is SdkOpening.Opening }
            }
                as? SdkOpening.Ready ?: return Result.retry()
        val client = ready.client
        val cancellation = FfiBackgroundCancellation()
        val report =
            try {
                client.backgroundSync(SYNC_DEADLINE_MS.toULong(), cancellation)
            } catch (stopped: CancellationException) {
                // WorkManager stopped the run: the SDK stops admitting and fetching.
                cancellation.cancel()
                throw stopped
            } catch (_: Exception) {
                return Result.retry()
            }
        // Kinds and counts only: a run names no account, message or person.
        android.util.Log.i(
            "Papo",
            "background sync: ${report.accounts.map { it.outcome }} " +
                "deliveries=${report.deliveries.size}",
        )
        application.notifications.showClaimed(client, report.deliveries)
        val failed =
            report.accounts.isNotEmpty() &&
                report.accounts.all { it.outcome == FfiBackgroundOutcome.FAILED }
        return if (failed) Result.retry() else Result.success()
    }

    companion object {
        /** Keeps the periodic job scheduled once, and cancels the previous client's jobs. */
        fun schedule(context: Context) {
            val work = WorkManager.getInstance(context)
            work.cancelAllWorkByTag(LEGACY_TAG)
            work.enqueueUniquePeriodicWork(
                WORK_NAME,
                ExistingPeriodicWorkPolicy.KEEP,
                PeriodicWorkRequestBuilder<BackgroundSyncWorker>(PERIOD_MINUTES, TimeUnit.MINUTES)
                    .setConstraints(
                        Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()
                    )
                    .build(),
            )
        }
    }
}
