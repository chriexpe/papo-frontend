package io.github.chriexpe.papo.compose

import android.content.Context
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch

/** Tentative native image selection. Applying its crop never dispatches a webhook mutation. */
private class WebhookImageDraft(private val owner: SdkSessionOwner) :
    ViewModel(owner.childScope()) {
    var editor by mutableStateOf<ImageSelection?>(null)
        private set

    var picture by mutableStateOf<ImageSelection?>(null)
        private set

    var crop by mutableStateOf<FfiCropRect?>(null)
        private set

    var opening by mutableStateOf(false)
        private set

    var error by mutableStateOf("")
        private set

    private var pickJob: Job? = null

    fun pick(context: Context, uri: Uri) {
        if (opening || owner.isRetiring) return
        opening = true
        error = ""
        pickJob = viewModelScope.launch {
            var selected: ImageSelection? = null
            try {
                selected = ImageSelection.read(context.applicationContext, owner.session, uri)
                ensureActive()
                editor?.close()
                editor = selected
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

    fun cancelEditor() {
        editor?.close()
        editor = null
    }

    fun clear() {
        picture?.close()
        picture = null
        crop = null
    }

    fun apply(crop: FfiCropRect?) {
        val selected = editor ?: return
        clear()
        picture = selected
        editor = null
        this.crop = crop
    }

    /** Explicit native discard only; composition teardown during recreation retains the draft. */
    fun discard() {
        pickJob?.cancel()
        pickJob = null
        cancelEditor()
        clear()
        error = ""
    }

    override fun onCleared() {
        discard()
    }
}

@Composable
internal fun SdkWebhookIdentityEditor(
    owner: SdkSessionOwner,
    state: SdkWebhookAdministrationState,
    id: String,
    dirty: (Boolean) -> Unit,
    saved: () -> Unit,
) {
    val draft = rememberSdkAdminPage(owner, "webhook-image/$id") { WebhookImageDraft(owner) }
    val context = LocalContext.current
    val picker =
        rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
            if (uri != null && !state.busy && !state.unknown) draft.pick(context, uri)
        }
    val selection = draft.picture
    val preview = selection?.let { selected ->
        val image =
            remember(owner, selected) {
                sdkMediaImage(SdkMediaInput.Staged(owner, selected.source))
            }
        val crop = draft.crop ?: FfiCropRect(0u, 0u, selected.info.width, selected.info.height)
        NativeWebhookAvatarDisplay { modifier ->
            CroppedEditorImage(
                image,
                selected.info.width.toInt(),
                selected.info.height.toInt(),
                0,
                crop,
                modifier,
            )
        }
    }
    NativeWebhookIdentityEditor(
        owner,
        sdkWebhookDisplay(state, draft::discard),
        id,
        dirty,
        saved,
        preview,
        draft.opening,
        draft.error,
        onRefresh = state::refresh,
        onPick = { if (!state.busy && !state.unknown) picker.launch("image/*") },
        onClearAvatar = draft::clear,
        onSave = { nickname, removed, done ->
            state.saveIdentity(id, nickname, removed, draft.picture, draft.crop) {
                draft.clear()
                done()
            }
        },
        externalAvatar = { hook, modifier -> SdkWebhookAvatar(owner, hook, modifier) },
        imageEditor = { applied ->
            draft.editor?.let { selected ->
                SdkProfileImageEditor(
                    selected,
                    ImageEditPurpose.Avatar,
                    draft::cancelEditor,
                    onApply = { _, crop ->
                        draft.apply(crop)
                        applied()
                    },
                    busy = state.busy,
                    applyEnabled = !state.unknown,
                    profileName = state.hooks.find { it.id == id }?.displayName.orEmpty(),
                    profilePreview = { modifier ->
                        state.hooks
                            .find { it.id == id }
                            ?.let { SdkWebhookAvatar(owner, it, modifier) }
                    },
                )
            }
        },
    )
}
