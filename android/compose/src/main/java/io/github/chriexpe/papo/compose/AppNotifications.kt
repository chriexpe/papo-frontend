package io.github.chriexpe.papo.compose

import android.app.Application
import android.util.Log
import com.papo.sdk.ServerListState
import com.papo.sdk.generated.FfiAccountId
import com.papo.sdk.generated.FfiClient
import com.papo.sdk.generated.FfiNotificationDelivery
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.notificationDeliveries
import com.papo.sdk.serverListDeliveries
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

/** How long a failed account loop first waits before it asks for the session again. */
private const val FIRST_RETRY_MS = 5_000L

/** The longest wait between asks, for an account that stays unreachable. */
private const val LONGEST_RETRY_MS = 300_000L

/**
 * The process's one consumer of the SDK's notification deliveries (desktop's `notifier`): for each
 * signed-in account, while the process lives, it takes each delivery the SDK claimed, checks its
 * target and shows it. The SDK owns which messages notify (account switches, channel modes, this
 * phone's layer, mutes, the open conversation) and the claim that a message is told once; this owns
 * only the Android presentation. Accounts come from the SDK's own list, so it keeps no registry.
 */
internal class AppNotifications(private val application: Application, private val sdk: AppSdk) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val loops = mutableMapOf<FfiAccountId, Job>()
    private var started = false

    /** Starts following the accounts once the SDK profile is open; later calls do nothing. */
    fun start() {
        if (started) return
        started = true
        scope.launch {
            sdk.opening.collectLatest { opening ->
                if (opening is SdkOpening.Ready) follow(opening.client)
            }
        }
    }

    private suspend fun follow(client: FfiClient) {
        val list = ServerListState()
        try {
            client.serverListDeliveries().collect { delivery ->
                list.apply(delivery)
                val accounts = list.accounts.items.map { it.id }.toSet()
                val several = list.servers.items.size >= 2
                loops.keys.filterNot { it in accounts }.forEach { loops.remove(it)?.cancel() }
                accounts
                    .filterNot { it in loops }
                    .forEach { account ->
                        loops[account] = scope.launch { deliver(client, account) { several } }
                    }
            }
        } finally {
            loops.values.forEach(Job::cancel)
            loops.clear()
            list.close()
        }
    }

    /** One account's deliveries, its session asked for again whenever it closes or is replaced. */
    private suspend fun deliver(client: FfiClient, account: FfiAccountId, several: () -> Boolean) {
        var wait = FIRST_RETRY_MS
        while (true) {
            try {
                val session = client.waitForSession(account)
                wait = FIRST_RETRY_MS
                showMessageText(session)
                session.notificationDeliveries().collect { show(session, it, several()) }
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (failure: Exception) {
                // The kind only: a failure names no message or person.
                Log.i("Papo", "notifications paused: ${failure::class.simpleName}")
                delay(wait)
                wait = (wait * 2).coerceAtMost(LONGEST_RETRY_MS)
            }
        }
    }

    /**
     * The old app always showed the message in its notification, and this one has no switch for it;
     * the SDK's phone layer starts with it hidden, so it is turned on (desktop does the same). The
     * account's own Show message switch still decides.
     */
    private suspend fun showMessageText(session: FfiSession) {
        val notifications = session.notifications()
        try {
            val settings = notifications.settings()
            if (!settings.preview) notifications.setSettings(settings.copy(preview = true))
        } finally {
            notifications.release()
        }
    }

    /**
     * Shows the deliveries a background run claimed (`backgroundSync` returns them rather than
     * queueing them): the same check, words and look as a live one.
     */
    fun showClaimed(client: FfiClient, deliveries: List<FfiNotificationDelivery>) {
        val several =
            runCatching { client.observeServers() }
                .getOrNull()
                ?.let { registry ->
                    try {
                        registry.snapshot().servers.size >= 2
                    } finally {
                        registry.cancel()
                        registry.close()
                    }
                } ?: false
        deliveries.forEach { delivery ->
            val account = delivery.snapshot().target.location().account
            val session = runCatching { client.session(account) }.getOrNull() ?: return@forEach
            show(session, delivery, several)
        }
    }

    private fun show(session: FfiSession, delivery: FfiNotificationDelivery, several: Boolean) {
        val notifications = session.notifications()
        try {
            val view = delivery.snapshot()
            // A banner for a channel the account no longer reads is dropped.
            if (runCatching { notifications.validateTarget(view.target) }.isFailure) return
            val location = view.target.location()
            val text = notifications.deliveryText(delivery)
            val names = lazy { memberNames(session) }
            val words = NotificationWords.of(text, several) { names.value[it] }
            DeliveryNotifications.post(
                application,
                NotifiedMessage(location.account, location.channelId, location.messageId),
                words,
                view.sound,
            )
        } finally {
            notifications.release()
        }
    }

    /** The account's listed members' names, read once for a mention in a notification. */
    private fun memberNames(session: FfiSession): Map<String, String> {
        val members = session.observeMembers()
        return try {
            members.snapshot().items.associate { it.id to it.name }
        } finally {
            members.cancel()
        }
    }
}
