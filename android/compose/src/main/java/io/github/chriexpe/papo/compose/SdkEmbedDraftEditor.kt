@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.papo.sdk.generated.*

/**
 * Staged native form fields only. Applying them is the original composer's or message form's job.
 */
@Stable
internal class SdkEmbedEditorFields(val original: List<FfiEmbedInput>, initialIndex: Int = 0) {
    var drafts by mutableStateOf(original.ifEmpty { listOf(emptySdkEmbed()) })
    var selected by mutableIntStateOf(initialIndex)
    var preview by mutableStateOf(false)

    val changed: Boolean
        get() = drafts != original && !(original.isEmpty() && drafts == listOf(emptySdkEmbed()))
}

/** Original fullscreen native authoring form; unsupported preview/preflight stay explicit gaps. */
@Composable
internal fun SdkEmbedDraftEditor(
    owner: SdkSessionOwner,
    fields: SdkEmbedEditorFields,
    files: List<FfiOutgoingAttachment>,
    onApply: (List<FfiEmbedInput>) -> Unit,
    onDismiss: () -> Unit,
    saving: Boolean = false,
    saveError: String = "",
    editingMessage: Boolean = false,
    applyEnabled: Boolean = true,
    applyLabel: Int? = null,
    editable: Boolean = true,
) {
    var confirmDiscard by remember { mutableStateOf(false) }
    val drafts = fields.drafts
    val current = fields.selected.coerceIn(0, (drafts.size - 1).coerceAtLeast(0))
    fun replace(next: List<FfiEmbedInput>) {
        if (editable && !saving && !owner.isRetiring) fields.drafts = next
    }
    fun close() {
        if (saving) return
        if (fields.changed) confirmDiscard = true else onDismiss()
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
                    TextButton(
                        enabled = applyEnabled && !saving && !owner.isRetiring,
                        onClick = { onApply(drafts) },
                    ) {
                        Text(
                            ui(
                                applyLabel
                                    ?: if (editingMessage) R.string.save else R.string.embed_apply
                            )
                        )
                    }
                }
                LazyRow(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    itemsIndexed(drafts) { index, _ ->
                        FilterChip(
                            current == index,
                            { fields.selected = index },
                            label = { Text(ui(R.string.embed_number, index + 1)) },
                        )
                    }
                    item {
                        AssistChip(
                            enabled = editable && !saving && drafts.size < 10,
                            onClick = {
                                replace(drafts + emptySdkEmbed())
                                fields.selected = drafts.size
                                fields.preview = false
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
                        !fields.preview,
                        { fields.preview = false },
                        label = { Text(ui(R.string.embed_edit_tab)) },
                    )
                    FilterChip(
                        fields.preview,
                        { fields.preview = true },
                        label = { Text(ui(R.string.embed_preview)) },
                    )
                    Spacer(Modifier.weight(1f))
                    if (drafts.isNotEmpty()) {
                        IconButton(
                            enabled = editable && !saving && current > 0,
                            onClick = {
                                replace(
                                    drafts.toMutableList().also {
                                        java.util.Collections.swap(it, current, current - 1)
                                    }
                                )
                                fields.selected = current - 1
                            },
                        ) {
                            Icon(Icons.Outlined.ArrowBack, ui(R.string.embed_move_before))
                        }
                        IconButton(
                            enabled = editable && !saving && current < drafts.lastIndex,
                            onClick = {
                                replace(
                                    drafts.toMutableList().also {
                                        java.util.Collections.swap(it, current, current + 1)
                                    }
                                )
                                fields.selected = current + 1
                            },
                        ) {
                            Icon(Icons.Outlined.ArrowForward, ui(R.string.embed_move_after))
                        }
                    }
                }
                Column(
                    Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    if (saveError.isNotEmpty())
                        Text(saveError, color = MaterialTheme.colorScheme.error)
                    if (drafts.isEmpty()) Text(ui(R.string.embed_no_cards))
                    else if (fields.preview) {
                        Text(
                            ui(R.string.embed_preview_note),
                            style = MaterialTheme.typography.bodySmall,
                        )
                        Text(
                            ui(R.string.sdk_embed_preview_unavailable),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    } else
                        key(current) {
                            SdkEmbedForm(
                                owner,
                                drafts[current],
                                files,
                                enabled = editable && !saving && !owner.isRetiring,
                            ) { next ->
                                replace(drafts.toMutableList().also { it[current] = next })
                            }
                            OutlinedButton(
                                onClick = {
                                    replace(drafts.filterIndexed { index, _ -> index != current })
                                    fields.selected = (current - 1).coerceAtLeast(0)
                                },
                                enabled = editable && !saving,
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
        if (saving)
            AlertDialog(
                onDismissRequest = {},
                properties =
                    DialogProperties(dismissOnBackPress = false, dismissOnClickOutside = false),
                confirmButton = {},
                text = {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(16.dp),
                    ) {
                        CircularProgressIndicator(Modifier.size(24.dp))
                        Text(ui(R.string.saving))
                    }
                },
            )
    }
}
