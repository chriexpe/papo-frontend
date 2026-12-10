package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/**
 * Native status for this channel page; every mutation goes through the shared channel operations.
 */
private class ChannelAdministrationRequests(private val owner: SdkSessionOwner) :
    ViewModel(owner.childScope()) {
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

    fun consumeNotice() {
        notice = null
    }

    fun refresh() {
        if (loading || busy || owner.isRetiring) return
        loading = true
        error = ""
        viewModelScope.launch {
            try {
                val result =
                    owner.session.operations().use { it.refreshMetadata(FfiMetadataScope.Channels) }
                result.context.use { it.validate() }
                if (
                    result.status is FfiRefreshStatus.Warning ||
                        result.status == FfiRefreshStatus.Unsupported
                )
                    throw FfiException.Unavailable()
                if (unknown) error = ui(R.string.sdk_settings_outcome_unknown)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                error = administrationReadFailureMessage(failure)
            } finally {
                loading = false
            }
        }
    }

    fun move(channel: FfiChannelItem, sibling: FfiChannelItem) {
        val from = channel.position
        val to = sibling.position
        if (
            from == null ||
                to == null ||
                administrationChannelMoveGroup(
                    channel.kind == FfiChannelKind.CATEGORY,
                    channel.parentId,
                ) !=
                    administrationChannelMoveGroup(
                        sibling.kind == FfiChannelKind.CATEGORY,
                        sibling.parentId,
                    )
        ) {
            error = ui(R.string.couldn_t_save_changes)
            return
        }
        mutate(ui(R.string.channel_moved)) {
            it.moveChannel(channel.id, FfiChangeChannelPositionRequest(from, to, null))
        }
    }

    fun save(id: String?, name: String, kind: String, topic: String, saved: () -> Unit) {
        val admitted = administrationTextValue(FfiAdministrationText.CHANNEL_NAME, name) ?: return
        val admittedTopic =
            administrationTextValue(FfiAdministrationText.CHANNEL_TOPIC, topic) ?: return
        val message =
            if (id != null) R.string.channel_saved
            else if (kind == "category") R.string.category_created else R.string.channel_created
        mutate(ui(message), saved) {
            if (id == null)
                it.createChannel(
                    FfiCreateChannelRequest(
                        admitted,
                        kind,
                        admittedTopic.takeUnless { kind == "category" },
                        null,
                        emptyList(),
                    )
                )
            else
                it.updateChannel(
                    id,
                    FfiUpdateChannelRequest(
                        admitted,
                        admittedTopic.takeUnless { kind == "category" },
                    ),
                )
        }
    }

    fun delete(id: String, saved: () -> Unit) =
        mutate(ui(R.string.channel_deleted), saved) { it.deleteChannel(id) }

    private fun mutate(
        message: String,
        acknowledged: () -> Unit = {},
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
}

@Composable
internal fun SdkChannelAdministration(
    owner: SdkSessionOwner,
    channels: SdkAdministrationChannels,
    open: (String, String) -> Unit,
) {
    val state = rememberSdkAdminPage(owner, "channel-list") { ChannelAdministrationRequests(owner) }
    val display =
        sdkAdministrationStatus(
            state.busy,
            state.loading || (!channels.ready && channels.failure == null),
            state.error.ifBlank { channels.failure?.let(::operationFailureMessage).orEmpty() },
            !state.unknown && !state.loading && channels.ready,
            { state.notice },
            state::consumeNotice,
            state::refresh,
        )
    val nativeRows = channels.nativeItems
    NativeChannelAdministrationList(
        nativeRows,
        display,
        onMove = { id, sibling ->
            val original = channels.items.firstOrNull { it.id == id }
            val adjacent = channels.items.firstOrNull { it.id == sibling }
            if (original != null && adjacent != null) state.move(original, adjacent)
        },
        open = open,
    )
}

@Composable
internal fun SdkChannelEditor(
    owner: SdkSessionOwner,
    channels: SdkAdministrationChannels,
    id: String?,
    category: Boolean,
    onDirty: (Boolean) -> Unit,
    onSaved: () -> Unit,
    open: (String, String) -> Unit,
) {
    val state =
        rememberSdkAdminPage(owner, "channel/${id ?: "new/$category"}") {
            ChannelAdministrationRequests(owner)
        }
    val display =
        sdkAdministrationStatus(
            state.busy,
            state.loading || (!channels.ready && channels.failure == null),
            state.error.ifBlank { channels.failure?.let(::operationFailureMessage).orEmpty() },
            !state.unknown && !state.loading && channels.ready,
            { state.notice },
            state::consumeNotice,
            state::refresh,
        )
    NativeChannelAdministrationEditor(
        channels.items.firstOrNull { it.id == id }?.administrationDisplay(),
        display,
        id,
        category,
        onDirty,
        onSaved,
        onSave = { name, kind, topic, saved -> state.save(id, name, kind, topic, saved) },
        onDelete = { saved -> if (id != null) state.delete(id, saved) },
        emojiPicker = { enabled, pick, modifier ->
            SdkAdministrationEmojiPicker(owner, enabled, pick, modifier)
        },
        open = open,
    )
}
