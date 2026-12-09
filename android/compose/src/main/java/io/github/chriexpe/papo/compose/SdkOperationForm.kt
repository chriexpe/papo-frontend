package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.LocalViewModelStoreOwner
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch

/** Exact SDK acknowledgment evidence, without retaining response values or one-time secrets. */
internal data class SdkFormReceipt(
    val context: FfiOperationContext,
    val kind: FfiOperationResultKind,
)

/** Native form lifetime only. The SDK owns dispatch, acknowledgment and projection refresh. */
internal open class SdkOperationForm(val session: FfiSession) : ViewModel() {
    var busy by mutableStateOf(false)
        private set

    var failure by mutableStateOf<Exception?>(null)
        private set

    var receipt by mutableStateOf<SdkFormReceipt?>(null)
        private set

    var refresh by mutableStateOf<FfiRefreshStatus?>(null)
        private set

    var visible = false
    private var operation: Job? = null

    val acknowledged: Boolean
        get() = receipt?.kind == FfiOperationResultKind.ACKNOWLEDGED

    val unknown: Boolean
        get() = failure is FfiOperationException.Unknown

    val canSubmit: Boolean
        get() = !busy && !unknown && !acknowledged

    /** A user edit starts a new form submission; a refresh button never calls this. */
    fun edited() {
        if (busy || unknown) return
        receipt?.context?.close()
        receipt = null
        refresh = null
        failure = null
    }

    /** Explicit duplicate-risk acknowledgment, after the person reviews the server state. */
    fun allowNewAttempt() {
        if (!busy && unknown) failure = null
    }

    fun submit(
        acknowledged: () -> Unit = {},
        // Returning true transfers owned response handles to this concrete, visible consumer.
        accept: (FfiOperationValue) -> Boolean = { false },
        request: suspend (FfiOperations) -> FfiOperationResult,
    ) {
        if (!canSubmit) return
        busy = true
        failure = null
        operation = viewModelScope.launch {
            try {
                val result = session.operations().use { request(it) }
                receipt?.context?.close()
                receipt = SdkFormReceipt(result.context, result.kind)
                refresh = result.refresh
                // Positive ACK cleanup precedes generation validation. A stale presentation cannot
                // turn an acknowledged password or image mutation back into an unsent form.
                var taken = false
                try {
                    if (result.kind == FfiOperationResultKind.ACKNOWLEDGED) acknowledged()
                    result.context.validate()
                    if (visible) taken = accept(result.value)
                } finally {
                    if (!taken) result.value.closeOwned()
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (error: Exception) {
                failure = error
            } finally {
                busy = false
            }
        }
    }

    fun refresh(scope: FfiMetadataScope) {
        if (busy) return
        busy = true
        operation = viewModelScope.launch {
            try {
                session.operations().use { operations ->
                    val result = operations.refreshMetadata(scope)
                    result.context.use {
                        it.validate()
                        refresh = result.status
                    }
                }
                // Unknown remains Unknown. A metadata read provides no mutation receipt.
                if (!unknown) failure = null
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (error: Exception) {
                if (!unknown) failure = error
            } finally {
                busy = false
            }
        }
    }

    /** The account route joins native work before releasing the original session wrapper. */
    open suspend fun closeForm() {
        viewModelScope.coroutineContext[Job]?.cancelAndJoin()
        receipt?.context?.close()
        receipt = null
    }

    override fun onCleared() {
        operation?.cancel()
        receipt?.context?.close()
        receipt = null
    }
}

/** Discard only handles actually returned to Kotlin; unopened nested SDK values stay in Rust. */
private fun FfiOperationValue.closeOwned() {
    when (this) {
        is FfiOperationValue.Message -> value.close()
        is FfiOperationValue.Reactors -> value.close()
        is FfiOperationValue.Audit -> {
            value.next?.close()
            value.entries.forEach { entry -> entry.metadata?.forEach { it.value.close() } }
        }
        is FfiOperationValue.PasswordReset ->
            (value as? FfiPasswordResetPreparation.Link)?.link?.close()
        else -> Unit
    }
}

@Composable
internal fun <Form : SdkOperationForm> rememberSdkForm(
    session: FfiSession,
    key: String,
    owner: ViewModelStoreOwner = checkNotNull(LocalViewModelStoreOwner.current),
    create: () -> Form,
): Form {
    val factory =
        remember(owner, session, key) {
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T = create() as T
            }
        }
    @Suppress("UNCHECKED_CAST")
    val form = viewModel<SdkOperationForm>(owner, "sdk-form/$key", factory) as Form
    require(form.session === session) { "A native form requires its original account owner" }
    DisposableEffect(form) {
        form.visible = true
        onDispose { form.visible = false }
    }
    return form
}

internal fun operationFailureMessage(failure: Exception): String =
    when (failure) {
        is FfiOperationException.InvalidInput -> ui(R.string.sdk_invalid_input)
        is FfiOperationException.NotFound -> ui(R.string.social_target_unavailable)
        is FfiOperationException.Session -> accountFailureMessage(failure.reason)
        is FfiOperationException.Boundary -> accountFailureMessage(failure.reason)
        is FfiOperationException.Image -> ui(R.string.sdk_operation_image_failed)
        else -> accountFailureMessage(failure)
    }

@Composable
internal fun SdkOperationStatus(form: SdkOperationForm, scope: FfiMetadataScope? = null) {
    SdkOperationFeedback(
        acknowledged = form.acknowledged,
        unknown = form.unknown,
        busy = form.busy,
        warning = form.refresh is FfiRefreshStatus.Warning,
        error = form.failure?.takeUnless { form.unknown }?.let(::operationFailureMessage),
        refresh = scope?.let { { form.refresh(it) } },
        allowNewAttempt = form::allowNewAttempt,
    )
}

@Composable
internal fun SdkOperationFeedback(
    acknowledged: Boolean,
    unknown: Boolean,
    busy: Boolean,
    warning: Boolean,
    error: String?,
    refresh: (() -> Unit)?,
    allowNewAttempt: () -> Unit,
) {
    Column {
        if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
        if (acknowledged)
            Text(ui(R.string.sdk_operation_saved), Modifier.testTag("operation-saved"))
        if (warning) {
            Text(ui(R.string.sdk_operation_refresh_warning))
            if (refresh != null)
                TextButton(
                    enabled = !busy,
                    onClick = refresh,
                    modifier = Modifier.testTag("operation-refresh"),
                ) {
                    Text(ui(R.string.sdk_operation_refresh))
                }
        }
        if (unknown) {
            Text(ui(R.string.sdk_operation_unknown))
            TextButton(
                enabled = !busy,
                onClick = allowNewAttempt,
                modifier = Modifier.testTag("operation-allow-new-attempt"),
            ) {
                Text(ui(R.string.sdk_operation_reviewed))
            }
        }
        if (error != null) SettingsError(error)
    }
}
