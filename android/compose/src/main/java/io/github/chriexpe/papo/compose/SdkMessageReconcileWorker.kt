package io.github.chriexpe.papo.compose

import android.content.Context
import androidx.work.*
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import com.papo.sdk.generated.FfiBackgroundCancellation
import com.papo.sdk.generated.FfiBackgroundOutcome
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CancellationException

private const val SDK_NOTIFICATION_WORK = "papo-sdk-notification-sync"

/** Android owns one periodic wake; the SDK scopes and bounds every account inside that wake. */
internal fun scheduleSdkNotifications(context: Context, enabled: Boolean) {
    val work = WorkManager.getInstance(context)
    if (!enabled) {
        work.cancelUniqueWork(SDK_NOTIFICATION_WORK)
        return
    }
    work.enqueueUniquePeriodicWork(
        SDK_NOTIFICATION_WORK,
        ExistingPeriodicWorkPolicy.UPDATE,
        PeriodicWorkRequest.Builder(SdkMessageReconcileWorker::class.java, 15, TimeUnit.MINUTES)
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 15, TimeUnit.MINUTES)
            .addTag(SDK_NOTIFICATION_WORK)
            .build(),
    )
}

/** Reuses the Application's one client; a stopped await cancels the SDK's bounded operation. */
class SdkMessageReconcileWorker(context: Context, parameters: WorkerParameters) :
    CoroutineWorker(context, parameters) {
    override suspend fun doWork(): Result {
        if (!sdkNotificationAvailable(applicationContext)) return Result.success()
        val cancellation = FfiBackgroundCancellation()
        try {
            val alerts = (applicationContext as PapoApplication).sdkMessageAlerts.await()
            val report = alerts.client.backgroundSync(25_000uL, cancellation)
            alerts.handoff(report.deliveries)
            return if (
                report.accounts.any {
                    it.outcome == FfiBackgroundOutcome.MORE ||
                        it.outcome == FfiBackgroundOutcome.FAILED ||
                        it.outcome == FfiBackgroundOutcome.INTERRUPTED ||
                        it.outcome == FfiBackgroundOutcome.UNSUPPORTED
                }
            )
                Result.retry()
            else Result.success()
        } catch (cancelled: CancellationException) {
            cancellation.cancel()
            throw cancelled
        } catch (_: Exception) {
            return Result.retry()
        } finally {
            cancellation.cancel()
            cancellation.close()
        }
    }
}

/**
 * B-058: provider auto-rendering can precede SDK claims. No registration or push wake is activated.
 */
class SdkMessagingService : FirebaseMessagingService() {
    override fun onNewToken(token: String) = Unit

    override fun onMessageReceived(message: RemoteMessage) = Unit

    override fun onDeletedMessages() = Unit
}
