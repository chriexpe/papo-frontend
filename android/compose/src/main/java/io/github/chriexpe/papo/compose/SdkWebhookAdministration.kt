package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** The webhook page's explicit reads and submissions; one-time credentials never live here. */
internal class SdkWebhookAdministrationState(private val owner: SdkSessionOwner) :
    ViewModel(owner.childScope()) {
    var hooks by mutableStateOf<List<NativeWebhookDisplay>>(emptyList())
        private set

    var loaded by mutableStateOf(false)
        private set

    var busy by mutableStateOf(false)
        private set

    var loading by mutableStateOf(false)
        private set

    var unknown by mutableStateOf(false)
        private set

    var error by mutableStateOf("")
        private set

    var notice by mutableStateOf<String?>(null)
        private set

    init {
        refresh()
    }

    fun consumeNotice() {
        notice = null
    }

    fun refresh() {
        if (loading || busy || owner.isRetiring) return
        loading = true
        error = ""
        viewModelScope.launch {
            try {
                hooks =
                    owner.session.operations().use { operations ->
                        operations.webhooks().readAdministration { value ->
                            val listed =
                                (value as? FfiOperationValue.Webhooks)?.value?.webhooks
                                    ?: throw FfiOperationException.InvalidData()
                            listed.map { it.nativeWebhook() }
                        }
                    }
                loaded = true
                if (unknown) error = ui(R.string.sdk_settings_outcome_unknown)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                loaded = false
                error = administrationReadFailureMessage(failure)
            } finally {
                loading = false
            }
        }
    }

    fun create(
        channel: String,
        name: String,
        acknowledged: () -> Unit,
        token: (NativeWebhookTokenDisplay) -> Unit,
    ) {
        val admitted = administrationTextValue(FfiAdministrationText.WEBHOOK_NAME, name) ?: return
        mutate(
            ui(R.string.sdk_admin_webhook_created),
            acknowledged,
            current = { value ->
                val created =
                    (value as? FfiOperationValue.CreatedWebhook)?.value
                        ?: throw FfiOperationException.InvalidData()
                val hook = created.webhook.nativeWebhook()
                token(NativeWebhookTokenDisplay(hook.id, hook.name, created.token.copyBytes()))
            },
        ) {
            it.createWebhook(FfiCreateWebhookRequest(channel, admitted))
        }
    }

    fun revoke(id: String, acknowledged: () -> Unit) =
        mutate(ui(R.string.webhook_revoked), acknowledged) { it.deleteWebhook(id) }

    fun saveIdentity(
        id: String,
        nickname: String,
        removed: Boolean,
        image: ImageSelection?,
        crop: FfiCropRect?,
        acknowledged: () -> Unit,
    ) {
        val admitted =
            administrationTextValue(FfiAdministrationText.WEBHOOK_DISPLAY_NAME, nickname) ?: return
        val current = hooks.find { it.id == id } ?: return
        if (image != null && admitted != current.displayName) {
            error = ui(R.string.sdk_admin_webhook_combined_gap)
            return
        }
        mutate(ui(R.string.webhook_identity_saved), acknowledged) { operations ->
            if (image != null) operations.updateWebhookImage(id, image.source, 0u, crop)
            else
                operations.updateWebhook(
                    id,
                    FfiUpdateWebhookIdentityRequest(
                        admitted,
                        if (removed) "" else null,
                        if (removed) "" else null,
                    ),
                )
        }
    }

    private fun mutate(
        message: String,
        acknowledged: () -> Unit,
        current: (FfiOperationValue) -> Unit = {},
        request: suspend (FfiOperations) -> FfiOperationResult,
    ) {
        if (busy || loading || unknown || owner.isRetiring) return
        busy = true
        error = ""
        viewModelScope.launch {
            var accepted = false
            try {
                val result = owner.session.operations().use { request(it) }
                val warning =
                    result.acceptAdministration({
                        accepted = true
                        acknowledged()
                    }) { value ->
                        current(value)
                        busy = false
                        refresh()
                    }
                notice = if (warning) administrationSavedWarning() else message
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (accepted) notice = administrationSavedWarning()
                else {
                    unknown = failure is FfiOperationException.Unknown
                    error = operationFailureMessage(failure)
                }
            } finally {
                busy = false
            }
        }
    }
}

private fun FfiWebhook.nativeWebhook() =
    NativeWebhookDisplay(
        id ?: throw FfiOperationException.InvalidData(),
        channelId ?: throw FfiOperationException.InvalidData(),
        name ?: throw FfiOperationException.InvalidData(),
        displayName.orEmpty(),
    )

@Composable
internal fun sdkWebhookDisplay(
    state: SdkWebhookAdministrationState,
    leave: () -> Unit = {},
): NativeWebhookManagementDisplay {
    val display =
        sdkAdministrationStatus(
            state.busy,
            state.loading,
            state.error,
            !state.unknown && !state.loading,
            { state.notice },
            state::consumeNotice,
            state::refresh,
            leave,
        )
    return NativeWebhookManagementDisplay(
        state.hooks,
        state.busy,
        state.loading,
        state.loaded,
        display.error,
        state.unknown,
        display.canSubmit,
    )
}

@Composable
internal fun SdkWebhookAdministration(
    owner: SdkSessionOwner,
    state: SdkWebhookAdministrationState,
    channels: List<NativeAdministrationChannelDisplay>,
    open: (String, String) -> Unit,
) {
    NativeWebhookAdministrationList(
        channels,
        sdkWebhookDisplay(state),
        state::refresh,
        state::revoke,
        avatar = { hook, modifier -> SdkWebhookAvatar(owner, hook, modifier) },
        open = open,
    )
}

@Composable
internal fun SdkWebhookCreation(
    state: SdkWebhookAdministrationState,
    channels: List<NativeAdministrationChannelDisplay>,
    dirty: (Boolean) -> Unit,
    saved: () -> Unit,
    token: (NativeWebhookTokenDisplay) -> Unit,
) {
    NativeWebhookCreation(
        channels.filter { it.kind != "category" && it.kind != "direct" },
        sdkWebhookDisplay(state),
        dirty,
        saved,
    ) { channel, name, done ->
        state.create(channel, name, done, token)
    }
}

@Composable
internal fun SdkWebhookAvatar(
    owner: SdkSessionOwner,
    hook: NativeWebhookDisplay,
    modifier: Modifier,
) {
    SdkAvatar(
        owner,
        FfiAvatarOwner.Webhook(hook.id),
        hook.displayName.ifBlank { hook.name },
        modifier,
    )
}
