package io.github.chriexpe.papo.compose

import android.content.Context
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.SecretBytes
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch

/** Native server draft submission and selected image, owned by the exact account screen. */
internal class ServerGeneralRequests(private val owner: SdkSessionOwner) :
    ViewModel(owner.childScope()) {
    var busy by mutableStateOf(false)
        private set

    var opening by mutableStateOf(false)
        private set

    var unknown by mutableStateOf(false)
        private set

    var error by mutableStateOf("")
        private set

    var notice by mutableStateOf<String?>(null)
        private set

    var image by mutableStateOf<ImageSelection?>(null)
        private set

    private var pickJob: Job? = null

    fun consumeNotice() {
        notice = null
    }

    fun pick(context: Context, uri: Uri) {
        if (busy || opening || unknown || owner.isRetiring) return
        opening = true
        error = ""
        pickJob = viewModelScope.launch {
            var selected: ImageSelection? = null
            try {
                selected = ImageSelection.read(context.applicationContext, owner.session, uri)
                ensureActive()
                image?.close()
                image = selected
                selected = null
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                ensureActive()
                error = ui(R.string.couldn_t_open_this_image)
            } finally {
                selected?.close()
                opening = false
            }
        }
    }

    fun dismissImage() {
        if (busy) return
        image?.close()
        image = null
    }

    fun discardImage() {
        pickJob?.cancel()
        pickJob = null
        dismissImage()
    }

    fun save(name: String, public: Boolean, password: String?, acknowledged: () -> Unit) {
        val admitted = administrationTextValue(FfiAdministrationText.SERVER_NAME, name) ?: return
        mutate(ui(R.string.server_saved), acknowledged) {
            it.patchServer(
                FfiPatchServerRequest(
                    admitted,
                    null,
                    null,
                    password?.let { text -> SecretBytes(text.encodeToByteArray()) },
                    public,
                )
            )
        }
    }

    fun saveImage(source: FfiStagedAttachment, crop: FfiCropRect?) =
        mutate(
            ui(R.string.server_picture_updated),
            {
                image?.close()
                image = null
            },
        ) {
            it.updateServerImage(source, 0u, crop)
        }

    fun refresh() {
        if (busy || owner.isRetiring) return
        busy = true
        error = ""
        viewModelScope.launch {
            try {
                owner.session.operations().use { operations ->
                    val refreshed = operations.refreshMetadata(FfiMetadataScope.Server)
                    refreshed.context.use { it.validate() }
                    if (
                        refreshed.status is FfiRefreshStatus.Warning ||
                            refreshed.status == FfiRefreshStatus.Unsupported
                    )
                        throw FfiException.Unavailable()
                }
                if (unknown) error = ui(R.string.sdk_settings_outcome_unknown)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                error = administrationReadFailureMessage(failure)
            } finally {
                busy = false
            }
        }
    }

    private fun mutate(
        message: String,
        acknowledged: () -> Unit,
        request: suspend (FfiOperations) -> FfiOperationResult,
    ) {
        if (busy || opening || unknown || owner.isRetiring) return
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
                    })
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

    override fun onCleared() {
        image?.close()
        image = null
    }
}

@Composable
internal fun rememberSdkServerGeneralRequests(owner: SdkSessionOwner): ServerGeneralRequests =
    rememberSdkAdminPage(owner, "server-general") { ServerGeneralRequests(owner) }

@Composable
internal fun SdkServerGeneral(
    owner: SdkSessionOwner,
    server: NativeAdministrationServerDisplay,
    ready: Boolean,
    dirty: (Boolean) -> Unit,
    saved: () -> Unit,
) {
    val state = rememberSdkServerGeneralRequests(owner)
    val context = LocalContext.current
    val picker =
        rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
            if (uri != null) state.pick(context, uri)
        }
    val display =
        sdkAdministrationStatus(
            state.busy,
            state.opening,
            state.error.ifBlank { if (!ready) ui(R.string.couldn_t_load_server_settings) else "" },
            ready && !state.unknown && server.capabilities.manageServer == true,
            { state.notice },
            state::consumeNotice,
            state::refresh,
            state::discardImage,
        )
    NativeGeneralAdministration(
        server,
        display,
        dirty,
        saved,
        state::save,
        onPick = { if (!state.busy && !state.unknown) picker.launch("image/*") },
        imageEditor = {
            state.image?.let { selection ->
                SdkProfileImageEditor(
                    selection,
                    ImageEditPurpose.ServerIcon,
                    state::dismissImage,
                    state::saveImage,
                    busy = state.busy,
                    applyEnabled = display.canSubmit && !state.opening,
                    error = display.error.takeIf(String::isNotBlank),
                    profileName = server.name,
                    profilePreview = server.icon,
                )
            }
        },
    )
}
