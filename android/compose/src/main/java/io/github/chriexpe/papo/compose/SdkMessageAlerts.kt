package io.github.chriexpe.papo.compose

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.runtime.*
import com.papo.sdk.ServerListState
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation
import com.papo.sdk.serverListDeliveries
import io.github.chriexpe.papo.notifications.MessageNotifications
import java.util.UUID
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.merge

internal val LocalSdkMessageAlerts = staticCompositionLocalOf<SdkMessageAlerts?> { null }

/** Actual native handoff results; they do not acknowledge or replay any shared claim. */
internal data class SdkNotificationDeliveryReport(
    val posted: Int = 0,
    val unavailable: Int = 0,
    val failed: Int = 0,
)

/**
 * Process delivery consumers follow Desktop's original-session tasks; SDK owns every policy/claim.
 */
internal class SdkMessageAlerts(
    context: Context,
    val client: FfiClient,
    parentScope: CoroutineScope,
) {
    private val context = context.applicationContext
    private val job = SupervisorJob(parentScope.coroutineContext[Job])
    private val scope =
        CoroutineScope(parentScope.coroutineContext + job + Dispatchers.Main.immediate)
    private val registry = ServerListState()

    private data class Consumer(val original: FfiSession, val job: Job)

    private val consumers = mutableMapOf<FfiAccountId, Consumer>()
    private var started = false
    private var closed = false
    private val preferences = this.context.getSharedPreferences(SDK_NATIVE_PREFERENCES, 0)
    private val preferenceListener = SharedPreferences.OnSharedPreferenceChangeListener { _, key ->
        if (key == "notifications-enabled") scope.launch { refresh() }
    }
    var deliveryReport by mutableStateOf(SdkNotificationDeliveryReport())
        private set

    var observing by mutableStateOf(false)
        private set

    fun start() {
        if (started || closed) return
        started = true
        preferences.registerOnSharedPreferenceChangeListener(preferenceListener)
        refresh()
        scope.launch {
            try {
                merge(
                        client.serverListDeliveries().map { registry.apply(it) },
                        sdkObservation(
                            open = { client.observeSessionChanges() },
                            next = { if (it.next()) Unit else null },
                            cancel = { it.cancel() },
                        ),
                    )
                    .collect {
                        observing = true
                        synchronize()
                        refresh()
                    }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                observing = false
            }
        }
    }

    /** Permission/resume hints affect native scheduling and OS presentation only. */
    fun refresh() {
        if (closed) return
        MessageNotifications.ensureChannel(
            context,
            ui(R.string.notification_channel_name),
            ui(R.string.notification_channel_description),
        )
        if (sdkNotificationAvailable(context)) pruneSdkNotifications(context, validate = true)
        else clearSdkNotifications(context)
        scheduleSdkNotifications(
            context,
            started && registry.accounts.items.isNotEmpty() && sdkNotificationAvailable(context),
        )
    }

    private fun synchronize() {
        val saved = registry.accounts.items.map { it.id }.toSet()
        val stopped = consumers.filter { (account, task) ->
            task.job.isCompleted || account !in saved || task.original.isClosed()
        }
        stopped.forEach { (account, task) ->
            consumers.remove(account)
            task.job.cancel()
        }
        registry.accounts.items.forEach { account ->
            if (account.id in consumers) return@forEach
            val original =
                try {
                    client.session(account.id)
                } catch (_: Exception) {
                    return@forEach
                }
            val task =
                scope.launch(start = CoroutineStart.UNDISPATCHED) {
                    try {
                        val service = original.notifications()
                        try {
                            coroutineScope {
                                launch {
                                    sdkObservation(
                                            open = { service.observeSettings() },
                                            next = { it.next() },
                                            cancel = { it.cancel() },
                                        )
                                        .collect {
                                            clearSdkMutedNotifications(context, service, it)
                                        }
                                }
                                while (isActive) {
                                    val delivery = service.nextDelivery()
                                    handoff(listOf(delivery))
                                }
                            }
                        } finally {
                            service.release()
                            service.close()
                        }
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        // Like Desktop session_tasks, a finished consumer restarts only after a
                        // registry/session change. An unavailable source never creates a retry
                        // loop.
                    } finally {
                        original.close()
                    }
                }
            consumers[account.id] = Consumer(original, task)
        }
    }

    /**
     * Consumes and releases every supplied handoff independently, including failed source captures.
     */
    suspend fun handoff(deliveries: List<FfiNotificationDelivery>): SdkNotificationDeliveryReport {
        var owned = 0
        try {
            return withContext(Dispatchers.Main.immediate) {
                var report = SdkNotificationDeliveryReport()
                for (delivery in deliveries) {
                    owned++
                    val result =
                        try {
                            if (closed) SdkNotificationHandoff.FAILED else deliver(delivery)
                        } catch (_: Exception) {
                            SdkNotificationHandoff.FAILED
                        } finally {
                            delivery.close()
                        }
                    report =
                        when (result) {
                            SdkNotificationHandoff.POSTED -> report.copy(posted = report.posted + 1)
                            SdkNotificationHandoff.UNAVAILABLE ->
                                report.copy(unavailable = report.unavailable + 1)
                            SdkNotificationHandoff.FAILED -> report.copy(failed = report.failed + 1)
                        }
                }
                deliveryReport = report
                report
            }
        } finally {
            // Dispatcher cancellation may happen before the native handoff starts at all.
            deliveries.drop(owned).forEach { it.close() }
        }
    }

    private fun deliver(delivery: FfiNotificationDelivery): SdkNotificationHandoff {
        var service: FfiNotifications? = null
        var target: FfiNotificationTarget? = null
        try {
            val source = delivery.source()
            service = source
            val facts = delivery.snapshot()
            target = facts.target
            val location = facts.target.location()
            val text = source.deliveryText(delivery)
            val members =
                source.sessionForTarget(facts.target).use { session ->
                    val subscription = session.observeMembers()
                    try {
                        subscription.snapshot().items
                    } finally {
                        subscription.cancel()
                        subscription.close()
                    }
                }
            val place = (text.place as? FfiNotificationPlace.Channel)?.name?.let { "#$it" }
            val title =
                listOfNotNull(text.sender ?: "Papo", place, text.server)
                    .filter { it.isNotBlank() }
                    .joinToString(" · ")
            val body = text.body?.let { sdkSnippetText(it, members) }.orEmpty()
            val tag =
                "$SDK_NOTIFICATION_TAG${location.account.serverId}:${location.account.userId}:${location.messageId}"
            val token = UUID.randomUUID().toString()
            source.validateTarget(facts.target)
            val result =
                postSdkNotification(
                    context,
                    SdkNotificationWords(
                        tag,
                        token,
                        "papo:${location.account.serverId}:${location.account.userId}:${location.channelId}",
                        title,
                        body,
                        facts.sound,
                    ),
                )
            if (result == SdkNotificationHandoff.POSTED) {
                val action = SdkNotificationAction(source, facts.target, facts.at)
                val previous = SdkPostedNotifications.items.posted(tag, token, action)
                service = null
                target = null
                previous?.close()
            }
            // Failure to inspect the native tray cannot erase an already successful post.
            runCatching { pruneSdkNotifications(context) }
            return result
        } finally {
            target?.close()
            service?.release()
            service?.close()
        }
    }

    suspend fun close() {
        if (closed) return
        closed = true
        preferences.unregisterOnSharedPreferenceChangeListener(preferenceListener)
        withContext(NonCancellable) {
            job.cancelAndJoin()
            consumers.clear()
            registry.close()
            clearSdkNotifications(context)
            scheduleSdkNotifications(context, false)
        }
    }
}
