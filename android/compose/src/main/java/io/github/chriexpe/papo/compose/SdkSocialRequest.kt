package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Native status of one open/block/hide form; the shared operations own every domain decision. */
internal class SdkSocialRequest(private val owner: SdkSessionOwner) :
    ViewModel(owner.childScope()) {
    var busy by mutableStateOf(false)
        private set

    var unknown by mutableStateOf(false)
        private set

    var error by mutableStateOf("")
        private set

    var notice by mutableStateOf<String?>(null)
        private set

    fun consumeNotice() {
        notice = null
    }

    fun submit(
        acknowledged: () -> Unit = {},
        currentResult: (FfiOperationValue) -> Unit = {},
        report: (String) -> Unit = {},
        request: suspend (FfiOperations) -> FfiOperationResult,
    ) {
        if (busy || unknown || owner.isRetiring) return
        busy = true
        error = ""
        viewModelScope.launch {
            var saved = false
            try {
                val result = owner.session.operations().use { request(it) }
                result.context.use {
                    if (result.kind != FfiOperationResultKind.ACKNOWLEDGED)
                        throw FfiOperationException.InvalidData()
                    saved = true
                    acknowledged()
                    it.validate()
                    currentResult(result.value)
                    if (
                        result.refresh is FfiRefreshStatus.Warning ||
                            result.refresh == FfiRefreshStatus.Unsupported
                    ) {
                        notice = ui(R.string.sdk_social_saved_refresh_failed)
                        report(notice!!)
                    }
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (saved) {
                    notice = ui(R.string.sdk_social_saved_refresh_failed)
                    report(notice!!)
                } else {
                    unknown = failure is FfiOperationException.Unknown
                    error = operationFailureMessage(failure)
                    report(error)
                }
            } finally {
                busy = false
            }
        }
    }
}

@Composable
internal fun rememberSdkSocialRequest(owner: SdkSessionOwner, key: String): SdkSocialRequest {
    val factory =
        remember(owner) {
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T =
                    SdkSocialRequest(owner) as T
            }
        }
    return viewModel(owner, "sdk-social/$key", factory)
}

@Composable
internal fun SdkBlockPersonDialog(
    owner: SdkSessionOwner,
    id: String,
    name: String,
    blocked: Boolean,
    onDismiss: () -> Unit,
    feedback: (String) -> Unit,
) {
    val state = rememberSdkSocialRequest(owner, "block/$id")
    val showFeedback by rememberUpdatedState(feedback)
    LaunchedEffect(state, state.notice) {
        state.notice?.let {
            state.consumeNotice()
            showFeedback(it)
        }
    }
    NativeBlockPersonDialog(
        name = name,
        blocked = blocked,
        busy = state.busy,
        error = state.error,
        canChange = !state.unknown,
        onChange = {
            state.submit(acknowledged = onDismiss) {
                if (blocked) it.unblockUser(id) else it.blockUser(id)
            }
        },
        onDismiss = onDismiss,
    )
}

@Composable
internal fun SdkDirectMessageOptions(
    owner: SdkSessionOwner,
    channel: FfiDirectMessageItem,
    onDismiss: () -> Unit,
    feedback: (String) -> Unit,
) {
    val state = rememberSdkSocialRequest(owner, "hide/${channel.channelId}")
    val showFeedback by rememberUpdatedState(feedback)
    LaunchedEffect(state, state.notice) {
        state.notice?.let {
            state.consumeNotice()
            showFeedback(it)
        }
    }
    NativeDirectMessageOptions(
        name = displayName(channel.nickname, channel.username) ?: ui(R.string.unknown),
        busy = state.busy || state.unknown,
        error = state.error,
        onHide = {
            state.submit(acknowledged = onDismiss) {
                if (
                    channel.account != owner.session.account() ||
                        channel.generation != owner.session.generation()
                )
                    throw FfiException.Superseded()
                it.closeDirectConversation(channel.channelId)
            }
        },
        onDismiss = onDismiss,
    )
}
