package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.papo.sdk.generated.*

/** The native staged list is applied atomically. SDK/backend admission validates its semantics. */
@Composable
internal fun SdkEmbedEditor(
    session: FfiSession,
    original: List<FfiEmbedInput>,
    files: List<FfiOutgoingAttachment>,
    onApply: (List<FfiEmbedInput>) -> Unit,
    onDismiss: () -> Unit,
    initialIndex: Int = 0,
    editingMessage: Boolean = false,
) {
    var drafts by
        rememberSaveable(stateSaver = SdkEmbedDraftSaver) {
            mutableStateOf(original.ifEmpty { listOf(emptySdkEmbed()) })
        }
    var selected by rememberSaveable { mutableIntStateOf(initialIndex) }
    var preview by rememberSaveable { mutableStateOf(false) }
    var confirmDiscard by rememberSaveable { mutableStateOf(false) }
    var bounds by remember { mutableStateOf<Rect?>(null) }
    val current = selected.coerceIn(0, drafts.lastIndex.coerceAtLeast(0))
    fun close() {
        if (drafts == original || (original.isEmpty() && drafts == listOf(emptySdkEmbed())))
            onDismiss()
        else confirmDiscard = true
    }
    Dialog(
        onDismissRequest = ::close,
        properties =
            DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            Column(
                Modifier.fillMaxSize().safeDrawingPadding().imePadding().testTag("embed-editor")
            ) {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    IconButton(onClick = ::close) {
                        Icon(Icons.Outlined.Close, ui(R.string.cancel))
                    }
                    Text(
                        ui(R.string.embed_editor_title),
                        Modifier.weight(1f),
                        style = MaterialTheme.typography.titleLarge,
                    )
                    TextButton(onClick = { onApply(drafts) }) {
                        Text(ui(if (editingMessage) R.string.save else R.string.embed_apply))
                    }
                }
                LazyRow(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    itemsIndexed(drafts) { index, _ ->
                        FilterChip(
                            current == index,
                            { selected = index },
                            label = { Text(ui(R.string.embed_number, index + 1)) },
                        )
                    }
                    item {
                        AssistChip(
                            onClick = {
                                drafts = drafts + emptySdkEmbed()
                                selected = drafts.lastIndex
                                preview = false
                            },
                            label = { Text(ui(R.string.embed_add)) },
                            leadingIcon = { Icon(Icons.Outlined.Add, null) },
                        )
                    }
                }
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    FilterChip(
                        !preview,
                        { preview = false },
                        label = { Text(ui(R.string.embed_edit_tab)) },
                    )
                    FilterChip(
                        preview,
                        { preview = true },
                        label = { Text(ui(R.string.embed_preview)) },
                    )
                    Spacer(Modifier.weight(1f))
                    if (drafts.isNotEmpty()) {
                        IconButton(
                            enabled = current > 0,
                            onClick = {
                                drafts =
                                    drafts.toMutableList().also {
                                        java.util.Collections.swap(it, current, current - 1)
                                    }
                                selected = current - 1
                            },
                        ) {
                            Icon(Icons.Outlined.ArrowBack, ui(R.string.embed_move_before))
                        }
                        IconButton(
                            enabled = current < drafts.lastIndex,
                            onClick = {
                                drafts =
                                    drafts.toMutableList().also {
                                        java.util.Collections.swap(it, current, current + 1)
                                    }
                                selected = current + 1
                            },
                        ) {
                            Icon(Icons.Outlined.ArrowForward, ui(R.string.embed_move_after))
                        }
                    }
                }
                Column(
                    Modifier.weight(1f)
                        .onGloballyPositioned { bounds = it.boundsInWindow() }
                        .verticalScroll(rememberScrollState())
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    if (drafts.isEmpty()) Text(ui(R.string.embed_no_cards))
                    else if (preview) {
                        Text(
                            ui(R.string.embed_preview_note),
                            style = MaterialTheme.typography.bodySmall,
                        )
                        CompositionLocalProvider(LocalMediaViewport provides bounds) {
                            SdkEmbedAuthoringPreview(session, drafts[current], files)
                        }
                    } else
                        key(current) {
                            SdkEmbedForm(drafts[current], files) { next ->
                                drafts = drafts.toMutableList().also { it[current] = next }
                            }
                            OutlinedButton(
                                onClick = {
                                    drafts = drafts.filterIndexed { index, _ -> index != current }
                                    selected = (current - 1).coerceAtLeast(0)
                                }
                            ) {
                                Icon(Icons.Outlined.DeleteOutline, null)
                                Spacer(Modifier.width(8.dp))
                                Text(ui(R.string.embed_remove))
                            }
                        }
                }
            }
        }
        if (confirmDiscard)
            AlertDialog(
                onDismissRequest = { confirmDiscard = false },
                title = { Text(ui(R.string.embed_discard_title)) },
                text = { Text(ui(R.string.embed_discard_description)) },
                confirmButton = { TextButton(onClick = onDismiss) { Text(ui(R.string.discard)) } },
                dismissButton = {
                    TextButton(onClick = { confirmDiscard = false }) { Text(ui(R.string.cancel)) }
                },
            )
    }
}

/** A refusal stays a refusal. Only an explicit user action may request an empty replacement. */
@Composable
internal fun SdkMessageEmbedReplacement(
    session: FfiSession,
    message: FfiMessage,
    replacement: List<FfiEmbedInput>?,
    enabled: Boolean,
    onChange: (List<FfiEmbedInput>?) -> Unit,
) {
    val prepared =
        remember(message) {
            try {
                Result.success(message.editableCustomEmbeds())
            } catch (error: FfiEmbedEditException) {
                Result.failure<List<FfiEmbedInput>>(error)
            }
        }
    var editing by rememberSaveable { mutableStateOf(false) }
    SdkEmbedReplacementControls(
        prepared.getOrNull(),
        prepared.isFailure,
        replacement,
        enabled,
        onEdit = { editing = true },
        onKeep = { onChange(null) },
        onRemove = { onChange(emptyList()) },
    )
    if (editing && prepared.isSuccess)
        SdkEmbedEditor(
            session,
            replacement ?: prepared.getOrThrow(),
            emptyList(),
            onApply = {
                onChange(it)
                editing = false
            },
            onDismiss = { editing = false },
            editingMessage = true,
        )
}

@Composable
internal fun SdkEmbedReplacementControls(
    original: List<FfiEmbedInput>?,
    protectedMedia: Boolean,
    replacement: List<FfiEmbedInput>?,
    enabled: Boolean,
    onEdit: () -> Unit,
    onKeep: () -> Unit,
    onRemove: () -> Unit,
) {
    var removing by rememberSaveable { mutableStateOf(false) }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(
            ui(
                when {
                    replacement == null -> R.string.sdk_embed_kept
                    replacement.isEmpty() -> R.string.sdk_embed_cleared
                    else -> R.string.sdk_embed_replaced
                }
            )
        )
        if (protectedMedia)
            Text(ui(R.string.sdk_embed_protected), style = MaterialTheme.typography.bodySmall)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TextButton(onClick = onEdit, enabled = enabled && original != null) {
                Text(ui(R.string.embed_editor_title))
            }
            if (replacement != null)
                TextButton(onClick = onKeep, enabled = enabled) {
                    Text(ui(R.string.sdk_embed_keep))
                }
            TextButton(onClick = { removing = true }, enabled = enabled) {
                Text(ui(R.string.sdk_embed_remove_all))
            }
        }
    }
    if (removing)
        AlertDialog(
            onDismissRequest = { removing = false },
            text = { Text(ui(R.string.sdk_embed_remove_confirm)) },
            confirmButton = {
                TextButton(
                    enabled = enabled,
                    onClick = {
                        onRemove()
                        removing = false
                    },
                ) {
                    Text(ui(R.string.remove))
                }
            },
            dismissButton = {
                TextButton(onClick = { removing = false }) { Text(ui(R.string.cancel)) }
            },
        )
}
