package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Native submission feedback only; the SDK publishes committed channel settings and mute expiry.
 */
internal class SdkNotificationPolicyState(val owner: SdkSessionOwner) :
    ViewModel(owner.childScope()) {
    var busy by mutableStateOf(false)
        private set

    var uncertain by mutableStateOf(false)
        private set

    var error by mutableStateOf("")
        private set

    var notice by mutableStateOf("")
        private set

    var selected by mutableStateOf("only_mentions")

    fun refresh() {
        if (busy || owner.isRetiring) return
        viewModelScope.launch {
            try {
                val result =
                    owner.session.operations().use {
                        it.refreshMetadata(FfiMetadataScope.Channels)
                    }
                result.context.use { it.validate() }
                if (
                    result.status is FfiRefreshStatus.Warning ||
                        result.status == FfiRefreshStatus.Unsupported
                )
                    error = ui(R.string.sdk_notification_settings_unknown)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                error = ui(R.string.sdk_notification_settings_unknown)
            }
        }
    }

    fun apply(channelId: String, policy: String) {
        if (busy || uncertain || owner.isRetiring) return
        busy = true
        error = ""
        notice = ""
        viewModelScope.launch {
            var acknowledged = false
            try {
                val result =
                    owner.session.operations().use {
                        it.updateChannelSettings(
                            channelId,
                            FfiUpdateChannelUserSettingRequest(policy),
                        )
                    }
                result.context.use {
                    if (result.kind != FfiOperationResultKind.ACKNOWLEDGED)
                        throw FfiOperationException.InvalidData()
                    acknowledged = true
                    notice =
                        ui(
                            R.string.notification_policy_result,
                            notificationPolicyLabel(policy),
                            uiQuantity(R.plurals.notification_policy_confirmed, 1),
                        )
                    it.validate()
                    if (
                        result.refresh is FfiRefreshStatus.Warning ||
                            result.refresh == FfiRefreshStatus.Unsupported
                    )
                        error = ui(R.string.sdk_notification_policy_refresh)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (acknowledged) error = ui(R.string.sdk_notification_policy_refresh)
                else {
                    uncertain = failure is FfiOperationException.Unknown
                    error =
                        if (uncertain) ui(R.string.sdk_notification_policy_unknown)
                        else ui(R.string.notification_policy_failed)
                }
            } finally {
                busy = false
            }
        }
    }

    fun mute(channelId: String, value: FfiChannelMute?) {
        if (busy || owner.isRetiring) return
        busy = true
        error = ""
        viewModelScope.launch {
            try {
                val service = owner.session.notifications()
                try {
                    withContext(NonCancellable) { service.setChannelMute(channelId, value) }
                } finally {
                    service.release()
                    service.close()
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                error = ui(R.string.sdk_notification_mute_failed)
            } finally {
                busy = false
            }
        }
    }

    fun applyAllUnavailable() {
        if (!busy) error = ui(R.string.sdk_notification_bulk_gap)
    }

    fun markChannelUnavailable() {
        if (!busy) error = ui(R.string.sdk_notification_channel_read_gap)
    }

    fun markServerRead() {
        if (busy || owner.isRetiring) return
        busy = true
        error = ""
        viewModelScope.launch {
            try {
                withContext(NonCancellable) { owner.session.markAllRead() }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                error = ui(R.string.sdk_notification_server_read_failed)
            } finally {
                busy = false
            }
        }
    }

    fun muteDuration(channelId: String, durationMs: Long) {
        try {
            mute(
                channelId,
                sdkMuteDeadline(Math.multiplyExact(System.currentTimeMillis(), 1_000L), durationMs),
            )
        } catch (_: ArithmeticException) {
            error = ui(R.string.sdk_notification_mute_failed)
        }
    }
}

@Composable
internal fun rememberSdkNotificationSettings(owner: SdkSessionOwner): FfiNotificationSettings? {
    var settings by remember(owner) { mutableStateOf<FfiNotificationSettings?>(null) }
    SdkSessionObservation(
        owner,
        remember(owner) {
            flow {
                val service = owner.session.notifications()
                try {
                    emitAll(
                        sdkObservation(
                            open = { service.observeSettings() },
                            next = { it.next() },
                            cancel = { it.cancel() },
                        )
                    )
                } finally {
                    service.release()
                    service.close()
                }
            }
        },
        onFailure = { settings = null },
        apply = { settings = it },
    )
    return settings
}

/**
 * Converts the tapped native duration once; expiry and clock-correction policy belong to the SDK.
 */
internal fun sdkMuteDeadline(nowUs: Long, durationMs: Long): FfiChannelMute =
    if (durationMs == Long.MAX_VALUE) FfiChannelMute.Indefinite
    else FfiChannelMute.Until(Math.addExact(nowUs, Math.multiplyExact(durationMs, 1_000L)))
