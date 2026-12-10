package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/**
 * Only native request status survives recreation; secret link text belongs to the mounted dialog.
 */
private class RecoveryLinkRequest(private val owner: SdkSessionOwner) :
    ViewModel(owner.childScope()) {
    var busy by mutableStateOf(false)
        private set

    var unknown by mutableStateOf(false)
        private set

    var error by mutableStateOf("")
        private set

    fun generate(id: String, deliver: (RecoveryLinkDisplay) -> Unit) {
        if (busy || unknown || owner.isRetiring) return
        busy = true
        error = ""
        viewModelScope.launch {
            var saved = false
            var link: FfiPasswordResetLink? = null
            try {
                val result = owner.session.operations().use { it.preparePasswordReset(id) }
                link =
                    ((result.value as? FfiOperationValue.PasswordReset)?.value
                            as? FfiPasswordResetPreparation.Link)
                        ?.link
                result.context.use {
                    if (result.kind != FfiOperationResultKind.ACKNOWLEDGED)
                        throw FfiOperationException.InvalidData()
                    saved = true
                    it.validate()
                    val received = link ?: throw FfiOperationException.InvalidData()
                    if (received.account() != owner.session.account() || received.target() != id)
                        throw FfiOperationException.InvalidData()
                    val bytes = received.exposeUrl().copyBytes()
                    try {
                        deliver(
                            RecoveryLinkDisplay(
                                bytes.toString(Charsets.UTF_8),
                                received.expiresAt(),
                            )
                        )
                    } finally {
                        bytes.fill(0)
                    }
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                unknown = !saved && failure is FfiOperationException.Unknown
                error =
                    if (saved) ui(R.string.sdk_social_saved_refresh_failed)
                    else operationFailureMessage(failure)
            } finally {
                link?.close()
                busy = false
            }
        }
    }
}

@Composable
internal fun SdkGenerateRecoveryLink(
    owner: SdkSessionOwner,
    id: String,
    name: String,
    onDismiss: () -> Unit,
) {
    val factory =
        remember(owner) {
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T =
                    RecoveryLinkRequest(owner) as T
            }
        }
    val state = viewModel<RecoveryLinkRequest>(owner, "sdk-reset-link/$id", factory)
    var receipt by remember(owner, id) { mutableStateOf<RecoveryLinkDisplay?>(null) }
    var mounted by remember(owner, id) { mutableStateOf(false) }
    DisposableEffect(owner, id) {
        mounted = true
        onDispose {
            mounted = false
            receipt = null
        }
    }
    NativeGenerateRecoveryLink(
        name = name,
        receipt = receipt,
        busy = state.busy,
        error = state.error,
        canGenerate = !state.unknown,
        onGenerate = { state.generate(id) { if (mounted) receipt = it } },
        onDismiss = onDismiss,
    )
}
