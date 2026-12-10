package io.github.chriexpe.papo.compose

import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.*
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch

/** Full typed replacement from the exact shared fidelity extractor, with one retained admission. */
private class SdkMessageEmbedFields(private val owner: SdkSessionOwner) :
    ViewModel(owner.childScope()) {
    var fields by mutableStateOf<SdkEmbedEditorFields?>(null)
        private set

    var refused by mutableStateOf(false)
        private set

    var busy by mutableStateOf(false)
        private set

    var error by mutableStateOf<Int?>(null)
        private set

    var localId by mutableStateOf<String?>(null)
        private set

    var completed by mutableIntStateOf(0)
        private set

    fun load(message: FfiMessage, embedId: String?) {
        if (fields != null || refused) return
        try {
            val inputs = message.editableCustomEmbeds()
            // Selection is a native tab index; fidelity/admission comes only from the extractor.
            val index =
                message
                    .snapshot()
                    .embeds
                    .orEmpty()
                    .filter { it.sourceType == "custom" }
                    .indexOfFirst { it.id == embedId }
                    .coerceAtLeast(0)
            fields = SdkEmbedEditorFields(inputs, index)
        } catch (_: FfiEmbedEditException) {
            refused = true
        } catch (_: Exception) {
            refused = true
        }
    }

    fun clear() {
        if (localId == null && !busy) {
            fields = null
            refused = false
            error = null
        }
    }

    fun save(message: FfiMessage, drafts: List<FfiEmbedInput>) {
        if (busy || owner.isRetiring) return
        val view = message.snapshot()
        val channel = view.channelId ?: return
        val id = view.id ?: return
        busy = true
        error = null
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            try {
                localId?.let { original ->
                    when (owner.session.outgoing().use { it.reconcileAdmission(original) }) {
                        FfiAdmissionOutcome.ADMITTED -> {
                            localId = null
                            fields = null
                            completed++
                        }
                        FfiAdmissionOutcome.NOT_ADMITTED -> {
                            localId = null
                            error = R.string.sdk_embed_edit_failed
                        }
                    }
                    return@launch
                }
                if (!owner.session.messagePresentation(message, null).actions.edit) {
                    error = R.string.sdk_embed_edit_failed
                    return@launch
                }
                // Recheck the latest original revision, never replace a fidelity refusal by [].
                message.editableCustomEmbeds()
                val local = UUID.randomUUID().toString()
                localId = local
                owner.session.outgoing().use {
                    it.enqueue(
                        channel,
                        local,
                        FfiOperationKind.Edit(
                            FfiMessageTarget.Remote(id),
                            view.content.orEmpty(),
                            drafts,
                        ),
                        nowMicros(),
                    )
                }
                localId = null
                fields = null
                completed++
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                error =
                    if (localId == null) R.string.sdk_embed_edit_failed
                    else R.string.sdk_message_outcome_unknown
            } finally {
                busy = false
            }
        }
    }
}

@Composable
internal fun SdkEditMessageEmbeds(
    owner: SdkSessionOwner,
    message: FfiMessage,
    embedId: String?,
    allowed: Boolean,
    onDismiss: () -> Unit,
) {
    val view = remember(message) { message.snapshot() }
    val state: SdkMessageEmbedFields =
        viewModel(owner, "message-embed-edit/${view.channelId}/${view.id}") {
            SdkMessageEmbedFields(owner)
        }
    val completed = remember { state.completed }
    LaunchedEffect(state) { state.load(message, embedId) }
    LaunchedEffect(state.completed) { if (state.completed > completed) onDismiss() }
    fun dismiss() {
        state.clear()
        onDismiss()
    }
    if (state.refused)
        AlertDialog(
            onDismissRequest = ::dismiss,
            title = { Text(ui(R.string.edit_embed)) },
            text = { Text(ui(R.string.sdk_embed_edit_unavailable)) },
            confirmButton = { TextButton(onClick = ::dismiss) { Text(ui(R.string.close)) } },
        )
    state.fields?.let { fields ->
        SdkEmbedDraftEditor(
            owner,
            fields,
            emptyList(),
            onApply = { state.save(message, it) },
            onDismiss = ::dismiss,
            saving = state.busy,
            saveError = state.error?.let { ui(it) }.orEmpty(),
            editingMessage = true,
            applyEnabled = allowed || state.localId != null,
            editable = state.localId == null,
            applyLabel =
                if (state.localId != null) R.string.sdk_message_check_status else R.string.save,
        )
    }
}
