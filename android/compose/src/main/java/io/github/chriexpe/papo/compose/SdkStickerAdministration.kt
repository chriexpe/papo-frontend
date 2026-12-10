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

/**
 * Native sticker upload/delete submissions; SDK preparation and catalog updates stay authoritative.
 */
private class StickerAdministrationRequests(private val owner: SdkSessionOwner) :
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

    fun save(name: String, crop: FfiCropRect?) {
        val selected = image ?: return
        mutate(
            ui(R.string.sticker_added),
            {
                image?.close()
                image = null
            },
        ) {
            it.createEmojiFromImage(name, selected.source, 0u, crop)
        }
    }

    fun delete(id: String, acknowledged: () -> Unit) =
        mutate(ui(R.string.sticker_deleted), acknowledged) { it.deleteEmoji(id) }

    fun refresh() {
        if (busy || owner.isRetiring) return
        busy = true
        error = ""
        viewModelScope.launch {
            try {
                owner.session.refreshEmojiCatalog()
                if (unknown) error = ui(R.string.sdk_settings_outcome_unknown)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                error = ui(R.string.couldn_t_load_server_settings)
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
internal fun SdkStickerAdministration(owner: SdkSessionOwner, catalog: SdkEmojiCatalogState) {
    val state = rememberSdkAdminPage(owner, "stickers") { StickerAdministrationRequests(owner) }
    val context = LocalContext.current
    val picker =
        rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
            if (uri != null) state.pick(context, uri)
        }
    val entries = remember(catalog.value) { catalog.value?.snapshot()?.emojis }
    val stickers =
        remember(entries) { entries?.map { NativeAdministrationStickerDisplay(it.id, it.name) } }
    val error =
        state.error.ifBlank {
            if (catalog.failed || catalog.closed) ui(R.string.couldn_t_load_server_settings) else ""
        }
    val display =
        sdkAdministrationStatus(
            state.busy,
            entries == null && error.isBlank(),
            error,
            !state.unknown && entries != null,
            { state.notice },
            state::consumeNotice,
            state::refresh,
            state::discardImage,
        )
    NativeServerStickerAdministration(
        stickers,
        display,
        state.opening,
        onPick = { picker.launch("image/*") },
        onDelete = state::delete,
        glyph = { sticker, size ->
            entries
                ?.firstOrNull { it.id == sticker.id }
                ?.let {
                    SdkEmojiGlyph(owner, FfiEmojiSuggestion.Custom(it), size)
                }
        },
        imageEditor = {
            state.image?.let { selected ->
                val source =
                    remember(owner, selected) {
                        sdkMediaImage(SdkMediaInput.Staged(owner, selected.source))
                    }
                NativeImageEditor(
                    source,
                    selected.filename,
                    selected.info.width.toInt(),
                    selected.info.height.toInt(),
                    ImageEditPurpose.Sticker,
                    state::dismissImage,
                    onApply = { crop, name -> state.save(name, crop) },
                    editable = !selected.info.animated,
                    busy = state.busy,
                    applyEnabled = display.canSubmit && !state.opening,
                    error = display.error.takeIf(String::isNotBlank),
                    sourceFormat = selected.info.format.name,
                    sourceBytes = remember(selected) { selected.source.sizeBytes() },
                )
            }
        },
    )
}
