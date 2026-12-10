@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*

/**
 * Blank native fields, not a validated card; SDK submission and backend validation stay decisive.
 */
internal fun emptySdkEmbed() =
    FfiEmbedInput(null, null, null, null, null, null, null, null, null, null, null)

private fun emptySdkEmbedMedia() = FfiEmbedMediaInput(null, null, null)

/**
 * Original native field layout. Optional backend values are changed only by an actual field edit.
 */
@Composable
internal fun SdkEmbedForm(
    owner: SdkSessionOwner,
    draft: FfiEmbedInput,
    files: List<FfiOutgoingAttachment>,
    enabled: Boolean = true,
    onChange: (FfiEmbedInput) -> Unit,
) {
    SdkEmbedText(draft.title, R.string.embed_title, 256, enabled = enabled) {
        onChange(draft.copy(title = it))
    }
    SdkEmbedText(
        draft.description,
        R.string.embed_description,
        4192,
        multiline = true,
        enabled = enabled,
    ) {
        onChange(draft.copy(description = it))
    }
    SdkEmbedText(draft.url, R.string.embed_url, 2048, enabled = enabled) {
        onChange(draft.copy(url = it))
    }
    SdkEmbedText(draft.color, R.string.embed_color, 7, enabled = enabled) {
        onChange(draft.copy(color = it))
    }
    SdkEmbedText(draft.siteName, R.string.embed_site, 256, enabled = enabled) {
        onChange(draft.copy(siteName = it))
    }
    SdkEmbedSection(ui(R.string.embed_author_footer)) {
        val author = draft.author ?: FfiEmbedAuthorInput(null, null, null)
        SdkEmbedText(author.name, R.string.embed_author, 256, enabled = enabled) {
            onChange(draft.copy(author = author.copy(name = it)))
        }
        SdkEmbedText(author.url, R.string.embed_author_url, 2048, enabled = enabled) {
            onChange(draft.copy(author = author.copy(url = it)))
        }
        SdkEmbedText(author.iconUrl, R.string.embed_author_icon, 2048, enabled = enabled) {
            onChange(draft.copy(author = author.copy(iconUrl = it)))
        }
        SdkEmbedText(
            draft.footer?.text,
            R.string.embed_footer,
            2048,
            multiline = true,
            enabled = enabled,
        ) {
            onChange(draft.copy(footer = FfiEmbedFooterInput(it)))
        }
    }
    SdkEmbedSection(ui(R.string.embed_media)) {
        Text(ui(R.string.embed_media_note), style = MaterialTheme.typography.bodySmall)
        SdkEmbedImageInput(owner, ui(R.string.embed_image), draft.image, files, enabled) {
            onChange(draft.copy(image = it))
        }
        SdkEmbedImageInput(owner, ui(R.string.embed_thumbnail), draft.thumbnail, files, enabled) {
            onChange(draft.copy(thumbnail = it))
        }
        SdkEmbedText(draft.video?.url, R.string.embed_video, 2048, enabled = enabled) { url ->
            onChange(
                draft.copy(
                    video =
                        url?.let {
                            (draft.video ?: FfiEmbedMediaInput(null, null, "video/mp4")).copy(
                                url = it
                            )
                        }
                )
            )
        }
        draft.video?.let { video ->
            var menu by remember { mutableStateOf(false) }
            Box {
                OutlinedButton(enabled = enabled, onClick = { menu = true }) {
                    Text(video.mimeType.orEmpty())
                }
                DropdownMenu(menu, onDismissRequest = { menu = false }) {
                    listOf("video/mp4", "video/webm", "video/ogg").forEach { mime ->
                        DropdownMenuItem(
                            enabled = enabled,
                            text = { Text(mime) },
                            onClick = {
                                menu = false
                                onChange(draft.copy(video = video.copy(mimeType = mime)))
                            },
                        )
                    }
                }
            }
        }
    }
    SdkEmbedSection(ui(R.string.embed_fields, draft.fields.orEmpty().size)) {
        val fields = draft.fields.orEmpty()
        fields.forEachIndexed { index, field ->
            ElevatedCard {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    fun update(next: FfiEmbedFieldInput) =
                        onChange(
                            draft.copy(fields = fields.toMutableList().also { it[index] = next })
                        )
                    SdkEmbedText(field.name, R.string.embed_field_name, 256, enabled = enabled) {
                        update(field.copy(name = it.orEmpty()))
                    }
                    SdkEmbedText(
                        field.value,
                        R.string.embed_field_value,
                        1024,
                        multiline = true,
                        enabled = enabled,
                    ) {
                        update(field.copy(value = it.orEmpty()))
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(ui(R.string.embed_field_inline), Modifier.weight(1f))
                        Switch(
                            field.inline == true,
                            enabled = enabled,
                            onCheckedChange = { update(field.copy(inline = it)) },
                        )
                        IconButton(
                            enabled = enabled,
                            onClick = {
                                onChange(
                                    draft.copy(fields = fields.filterIndexed { i, _ -> i != index })
                                )
                            },
                        ) {
                            Icon(Icons.Outlined.DeleteOutline, ui(R.string.embed_remove_field))
                        }
                    }
                }
            }
        }
        OutlinedButton(
            enabled = enabled && fields.size < 25,
            onClick = { onChange(draft.copy(fields = fields + FfiEmbedFieldInput("", "", false))) },
        ) {
            Text(ui(R.string.embed_add_field))
        }
    }
}

@Composable
private fun SdkEmbedSection(title: String, content: @Composable ColumnScope.() -> Unit) {
    var expanded by rememberSaveable { mutableStateOf(false) }
    OutlinedCard(Modifier.fillMaxWidth()) {
        Row(
            Modifier.fillMaxWidth().clickable { expanded = !expanded }.padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(title, Modifier.weight(1f), style = MaterialTheme.typography.titleSmall)
            Icon(
                if (expanded) Icons.Outlined.ExpandLess else Icons.Outlined.ExpandMore,
                ui(if (expanded) R.string.embed_collapse else R.string.embed_expand),
            )
        }
        if (expanded)
            Column(
                Modifier.padding(horizontal = 16.dp).padding(bottom = 16.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
                content = content,
            )
    }
}

@Composable
private fun SdkEmbedText(
    value: String?,
    label: Int,
    limit: Int,
    multiline: Boolean = false,
    enabled: Boolean = true,
    onChange: (String?) -> Unit,
) {
    OutlinedTextField(
        value.orEmpty(),
        enabled = enabled,
        onValueChange = { onChange(it.takeUnless(String::isEmpty)) },
        label = { Text(ui(label)) },
        modifier = Modifier.fillMaxWidth().testTag("embed-field-$label"),
        singleLine = !multiline,
        minLines = if (multiline) 3 else 1,
        maxLines = if (multiline) 8 else 1,
        // These are the original field hints; no native validator claims the card is admissible.
        supportingText = {
            if (!value.isNullOrEmpty()) Text("${value.codePointsCount()} / $limit")
        },
    )
}

@Composable
private fun SdkEmbedImageInput(
    owner: SdkSessionOwner,
    label: String,
    value: FfiEmbedMediaInput?,
    files: List<FfiOutgoingAttachment>,
    enabled: Boolean,
    onChange: (FfiEmbedMediaInput?) -> Unit,
) {
    var menu by remember { mutableStateOf(false) }
    Text(label, style = MaterialTheme.typography.labelLarge)
    if (!value?.attachmentName.isNullOrEmpty()) {
        InputChip(
            true,
            enabled = enabled,
            onClick = { menu = true },
            label = {
                Text(
                    value!!.attachmentName.orEmpty(),
                    maxLines = 1,
                    overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                )
            },
            trailingIcon = {
                IconButton(enabled = enabled, onClick = { onChange(null) }) {
                    Icon(Icons.Outlined.Close, ui(R.string.remove))
                }
            },
        )
    } else
        OutlinedTextField(
            value?.url.orEmpty(),
            enabled = enabled,
            onValueChange = { url ->
                onChange(
                    url.takeIf { it.isNotBlank() }?.let { emptySdkEmbedMedia().copy(url = it) }
                )
            },
            label = { Text(ui(R.string.embed_https_image)) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
    val choices = mutableListOf<FfiOutgoingAttachment>()
    files.forEach { file ->
        key(file.payload, file.filename) {
            val staged = rememberAttachmentPreview(file.payload)
            if (staged != null) {
                val kind by rememberSdkAttachmentKind(owner, staged, file.filename)
                if (
                    kind in listOf(FfiAttachmentKind.IMAGE, FfiAttachmentKind.GIF) &&
                        !file.spoiler &&
                        files.count { it.filename == file.filename } == 1
                )
                    choices += file
            }
        }
    }
    if (choices.isNotEmpty())
        Box {
            TextButton(enabled = enabled, onClick = { menu = true }) {
                Text(ui(R.string.embed_use_attachment))
            }
            DropdownMenu(menu, onDismissRequest = { menu = false }) {
                choices.forEach { file ->
                    DropdownMenuItem(
                        enabled = enabled,
                        text = { Text(file.filename) },
                        onClick = {
                            menu = false
                            onChange(emptySdkEmbedMedia().copy(attachmentName = file.filename))
                        },
                    )
                }
            }
        }
}
