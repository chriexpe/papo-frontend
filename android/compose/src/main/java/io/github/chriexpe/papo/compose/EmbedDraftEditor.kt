@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.ArrowForward
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.papo.sdk.generated.FfiEmbedInput
import com.papo.sdk.generated.FfiEmbedInputIssue
import com.papo.sdk.generated.FfiEmbedInputPart
import com.papo.sdk.generated.FfiEmbedInputProblem

/** The most custom embeds one message carries (the SDK's `MAX_EMBEDS`). */
private const val MAX_EMBEDS = 10

/**
 * The custom embed editor, in the established layout: a chip per card, Edit and Preview, the
 * backend's rules from the SDK under the header. Cancel discards the staged list; Apply hands the
 * complete list to its owner at once.
 */
@Composable
internal fun EmbedDraftEditor(
    original: List<FfiEmbedInput>,
    files: List<EmbedFile>,
    onApply: (List<FfiEmbedInput>) -> Unit,
    onDismiss: () -> Unit,
    initialIndex: Int = 0,
    saving: Boolean = false,
    saveError: String = "",
    editingMessage: Boolean = false,
) {
    var drafts by remember { mutableStateOf(original.ifEmpty { listOf(newEmbed()) }) }
    var selected by rememberSaveable { mutableIntStateOf(initialIndex) }
    var preview by rememberSaveable { mutableStateOf(false) }
    var confirmDiscard by remember { mutableStateOf(false) }
    val issues = remember(drafts, files) { embedIssues(drafts, files) }
    val current = selected.coerceIn(0, (drafts.size - 1).coerceAtLeast(0))
    fun replace(next: List<FfiEmbedInput>) {
        if (!saving) drafts = next
    }
    fun close() {
        if (saving) return
        if (drafts == original || (original.isEmpty() && drafts == listOf(newEmbed()))) onDismiss()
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
                    TextButton(
                        enabled = !saving && issues.isEmpty(),
                        onClick = { onApply(drafts) },
                    ) {
                        Text(ui(if (editingMessage) R.string.save else R.string.embed_apply))
                    }
                }
                LazyRow(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    itemsIndexed(drafts) { index, _ ->
                        FilterChip(
                            selected = current == index,
                            onClick = { selected = index },
                            label = { Text(ui(R.string.embed_number, index + 1)) },
                        )
                    }
                    item {
                        AssistChip(
                            enabled = drafts.size < MAX_EMBEDS,
                            onClick = {
                                replace(drafts + newEmbed())
                                selected = drafts.size - 1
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
                        onClick = { preview = false },
                        label = { Text(ui(R.string.embed_edit_tab)) },
                    )
                    FilterChip(
                        preview,
                        onClick = { preview = true },
                        label = { Text(ui(R.string.embed_preview)) },
                    )
                    Spacer(Modifier.weight(1f))
                    if (drafts.isNotEmpty()) {
                        IconButton(
                            enabled = current > 0,
                            onClick = {
                                val next = drafts.toMutableList()
                                java.util.Collections.swap(next, current, current - 1)
                                replace(next)
                                selected = current - 1
                            },
                        ) {
                            Icon(
                                Icons.AutoMirrored.Outlined.ArrowBack,
                                ui(R.string.embed_move_before),
                            )
                        }
                        IconButton(
                            enabled = current < drafts.lastIndex,
                            onClick = {
                                val next = drafts.toMutableList()
                                java.util.Collections.swap(next, current, current + 1)
                                replace(next)
                                selected = current + 1
                            },
                        ) {
                            Icon(
                                Icons.AutoMirrored.Outlined.ArrowForward,
                                ui(R.string.embed_move_after),
                            )
                        }
                    }
                }
                Column(
                    Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    if (saveError.isNotEmpty())
                        Text(saveError, color = MaterialTheme.colorScheme.error)
                    issues.forEach {
                        Text(
                            embedIssueText(it),
                            color = MaterialTheme.colorScheme.error,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                    if (drafts.isEmpty()) Text(ui(R.string.embed_no_cards))
                    else if (preview) {
                        Text(
                            ui(R.string.embed_preview_note),
                            style = MaterialTheme.typography.bodySmall,
                        )
                        EmbedAuthoringPreview(drafts[current])
                    } else
                        key(current) {
                            EmbedForm(
                                drafts[current],
                                files,
                                onChange = { next ->
                                    replace(drafts.toMutableList().also { it[current] = next })
                                },
                            )
                            OutlinedButton(
                                onClick = {
                                    replace(drafts.filterIndexed { index, _ -> index != current })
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
        // Keep the staged cards mounted on failure, and hold edits and Back while the server
        // mutation is pending. The owner's unsent chat draft is never involved.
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

/** One broken rule, as before: "Embed 2 · Title: at most 256 characters". */
private fun embedIssueText(issue: FfiEmbedInputIssue): String {
    val part =
        ui(
            when (issue.part) {
                FfiEmbedInputPart.TITLE -> R.string.embed_title
                FfiEmbedInputPart.DESCRIPTION -> R.string.embed_description
                FfiEmbedInputPart.SITE_NAME -> R.string.embed_site
                FfiEmbedInputPart.AUTHOR -> R.string.embed_author
                FfiEmbedInputPart.FOOTER -> R.string.embed_footer
                FfiEmbedInputPart.COLOUR -> R.string.embed_color
                FfiEmbedInputPart.LINK -> R.string.embed_url
                FfiEmbedInputPart.AUTHOR_LINK -> R.string.embed_author_url
                FfiEmbedInputPart.AUTHOR_ICON -> R.string.embed_author_icon
                FfiEmbedInputPart.IMAGE -> R.string.embed_image
                FfiEmbedInputPart.THUMBNAIL -> R.string.embed_thumbnail
                FfiEmbedInputPart.VIDEO -> R.string.embed_video
                FfiEmbedInputPart.FIELD_NAME -> R.string.embed_field_name
                FfiEmbedInputPart.FIELD_VALUE -> R.string.embed_field_value
                FfiEmbedInputPart.FIELDS -> R.string.embed_fields_label
                FfiEmbedInputPart.TOTAL_TEXT -> R.string.embed_total
                FfiEmbedInputPart.EMBEDS,
                FfiEmbedInputPart.EMBED,
                FfiEmbedInputPart.UNSUPPORTED -> R.string.embed_editor_title
            }
        )
    val reason =
        when (val problem = issue.problem) {
            is FfiEmbedInputProblem.TooLong -> ui(R.string.embed_limit, problem.limit.toInt())
            is FfiEmbedInputProblem.TooMany -> ui(R.string.embed_limit, problem.limit.toInt())
            FfiEmbedInputProblem.Colour -> ui(R.string.embed_invalid_color)
            FfiEmbedInputProblem.Attachment -> ui(R.string.embed_invalid_attachment)
            FfiEmbedInputProblem.MediaType -> ui(R.string.embed_invalid_mime)
            FfiEmbedInputProblem.Empty -> ui(R.string.embed_empty_card)
            FfiEmbedInputProblem.Link,
            FfiEmbedInputProblem.Unsupported -> ui(R.string.embed_invalid_url)
        }
    return ui(R.string.embed_issue, issue.embedIndex.toInt() + 1, part, reason)
}
