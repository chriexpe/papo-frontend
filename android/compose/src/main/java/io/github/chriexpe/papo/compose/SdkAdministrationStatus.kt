package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.*

/** Native page controllers belong to the exact session's existing ViewModel store. */
@Composable
internal inline fun <reified T : ViewModel> rememberSdkAdminPage(
    owner: SdkSessionOwner,
    key: String,
    crossinline create: () -> T,
): T {
    val factory =
        remember(owner, key) {
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <V : ViewModel> create(modelClass: Class<V>): V = create() as V
            }
        }
    return viewModel(owner, "sdk-administration/$key", factory)
}

/**
 * Reads and writes remain the SDK's operations. These are only the original header/status slots.
 */
@Composable
internal fun sdkAdministrationStatus(
    busy: Boolean,
    loading: Boolean,
    error: String,
    canSubmit: Boolean,
    notice: () -> String?,
    consumeNotice: () -> Unit,
    refresh: () -> Unit,
    leave: () -> Unit = {},
): NativeAdministrationPageDisplay {
    val feedback = LocalNativeAdministrationFeedback.current
    val allowed = LocalSdkAdministrationCanSubmit.current
    val failure = error.ifBlank {
        if (!allowed) ui(R.string.sdk_admin_permission_unavailable) else ""
    }
    SideEffect {
        feedback.busy = busy
        feedback.loading = loading
        feedback.error = failure
        feedback.refresh = refresh
        feedback.leave = leave
    }
    val pending = notice()
    val currentNotice by rememberUpdatedState(notice)
    val consume by rememberUpdatedState(consumeNotice)
    fun announce() {
        currentNotice()?.let {
            consume()
            feedback.saved(it)
        }
    }
    LaunchedEffect(pending) { announce() }
    // Save can pop its form in the same main-thread turn as the acknowledgment.
    DisposableEffect(feedback) { onDispose { announce() } }
    return NativeAdministrationPageDisplay(
        busy,
        loading,
        failure,
        canSubmit && allowed,
    )
}

/**
 * Acknowledgment may clean or close the submitted original native form. A native route callback
 * must guard that same form's mounted/current route; it must never pop a newer destination. New
 * result payloads and refresh effects run only after current context validation.
 */
internal fun FfiOperationResult.acceptAdministration(
    acknowledged: () -> Unit,
    current: (FfiOperationValue) -> Unit = {},
): Boolean = context.use {
    if (kind != FfiOperationResultKind.ACKNOWLEDGED) throw FfiOperationException.InvalidData()
    acknowledged()
    it.validate()
    current(value)
    refresh is FfiRefreshStatus.Warning || refresh == FfiRefreshStatus.Unsupported
}

/** A read result carries a current operation context but no mutation acknowledgment. */
internal fun <T> FfiOperationResult.readAdministration(read: (FfiOperationValue) -> T): T =
    context.use {
        if (kind != FfiOperationResultKind.READ) throw FfiOperationException.InvalidData()
        it.validate()
        read(value)
    }

internal fun administrationSavedWarning() =
    ui(R.string.saved_but_couldn_t_refresh_the_server_1_s, ui(R.string.refresh_failed))

/** Read failures stay in the existing load/error slot and never imply a mutation was sent. */
internal fun administrationReadFailureMessage(failure: Exception): String =
    when (failure) {
        is FfiOperationException.Session -> accountFailureMessage(failure.reason)
        is FfiOperationException.Boundary -> accountFailureMessage(failure.reason)
        else -> ui(R.string.couldn_t_load_server_settings)
    }
