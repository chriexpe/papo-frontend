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

@Composable
internal fun SdkEmbedForm(
    draft: FfiEmbedInput,
    files: List<FfiOutgoingAttachment>,
    onChange: (FfiEmbedInput) -> Unit,
) {
    SdkEmbedText(draft.title, R.string.embed_title) { onChange(draft.copy(title = it)) }
    SdkEmbedText(draft.description, R.string.embed_description, multiline = true) {
        onChange(draft.copy(description = it))
    }
    SdkEmbedText(draft.url, R.string.embed_url) { onChange(draft.copy(url = it)) }
    SdkEmbedText(draft.color, R.string.embed_color) { onChange(draft.copy(color = it)) }
    SdkEmbedText(draft.siteName, R.string.embed_site) { onChange(draft.copy(siteName = it)) }
    SdkEmbedSection(ui(R.string.embed_author_footer)) {
        val author = draft.author ?: FfiEmbedAuthorInput(null, null, null)
        SdkEmbedText(author.name, R.string.embed_author) {
            onChange(draft.copy(author = author.copy(name = it)))
        }
        SdkEmbedText(author.url, R.string.embed_author_url) {
            onChange(draft.copy(author = author.copy(url = it)))
        }
        SdkEmbedText(author.iconUrl, R.string.embed_author_icon) {
            onChange(draft.copy(author = author.copy(iconUrl = it)))
        }
        SdkEmbedText(draft.footer?.text, R.string.embed_footer, multiline = true) {
            onChange(draft.copy(footer = FfiEmbedFooterInput(it)))
        }
    }
    SdkEmbedSection(ui(R.string.embed_media)) {
        Text(ui(R.string.embed_media_note), style = MaterialTheme.typography.bodySmall)
        SdkEmbedImageInput(ui(R.string.embed_image), draft.image, files) {
            onChange(draft.copy(image = it))
        }
        SdkEmbedImageInput(ui(R.string.embed_thumbnail), draft.thumbnail, files) {
            onChange(draft.copy(thumbnail = it))
        }
        SdkEmbedText(draft.video?.url, R.string.embed_video) { url ->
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
                OutlinedButton(onClick = { menu = true }) {
                    Text(video.mimeType ?: ui(R.string.sdk_embed_video_mime))
                }
                DropdownMenu(menu, onDismissRequest = { menu = false }) {
                    listOf("video/mp4", "video/webm", "video/ogg").forEach { mime ->
                        DropdownMenuItem(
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
    SdkEmbedSection(ui(R.string.embed_fields, draft.fields?.size ?: 0)) {
        draft.fields.orEmpty().forEachIndexed { index, field ->
            ElevatedCard {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    fun update(next: FfiEmbedFieldInput) =
                        onChange(
                            draft.copy(
                                fields =
                                    draft.fields.orEmpty().toMutableList().also { it[index] = next }
                            )
                        )
                    SdkEmbedText(field.name, R.string.embed_field_name) {
                        update(field.copy(name = it.orEmpty()))
                    }
                    SdkEmbedText(field.value, R.string.embed_field_value, multiline = true) {
                        update(field.copy(value = it.orEmpty()))
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(ui(R.string.embed_field_inline), Modifier.weight(1f))
                        Switch(field.inline == true, { update(field.copy(inline = it)) })
                        IconButton(
                            onClick = {
                                onChange(
                                    draft.copy(
                                        fields =
                                            draft.fields.orEmpty().filterIndexed { i, _ ->
                                                i != index
                                            }
                                    )
                                )
                            }
                        ) {
                            Icon(Icons.Outlined.DeleteOutline, ui(R.string.embed_remove_field))
                        }
                    }
                }
            }
        }
        OutlinedButton(
            onClick = {
                onChange(
                    draft.copy(fields = draft.fields.orEmpty() + FfiEmbedFieldInput("", "", null))
                )
            }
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
                if (expanded) ui(R.string.embed_collapse) else ui(R.string.embed_expand),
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
    multiline: Boolean = false,
    onChange: (String?) -> Unit,
) {
    OutlinedTextField(
        value.orEmpty(),
        { onChange(it.takeIf(String::isNotEmpty)) },
        label = { Text(ui(label)) },
        modifier = Modifier.fillMaxWidth().testTag("embed-field-$label"),
        singleLine = !multiline,
        minLines = if (multiline) 3 else 1,
        maxLines = if (multiline) 8 else 1,
    )
}

@Composable
private fun SdkEmbedImageInput(
    label: String,
    value: FfiEmbedMediaInput?,
    files: List<FfiOutgoingAttachment>,
    onChange: (FfiEmbedMediaInput?) -> Unit,
) {
    var menu by remember { mutableStateOf(false) }
    Text(label, style = MaterialTheme.typography.labelLarge)
    if (value?.attachmentName != null)
        InputChip(
            true,
            onClick = { menu = true },
            label = { Text(value.attachmentName.orEmpty(), maxLines = 1) },
            trailingIcon = {
                IconButton(onClick = { onChange(null) }) {
                    Icon(Icons.Outlined.Close, ui(R.string.remove))
                }
            },
        )
    else
        OutlinedTextField(
            value?.url.orEmpty(),
            { url ->
                onChange(
                    url.takeIf(String::isNotEmpty)?.let {
                        (value ?: FfiEmbedMediaInput(null, null, null)).copy(url = it)
                    }
                )
            },
            label = { Text(ui(R.string.embed_https_image)) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
    if (files.isNotEmpty())
        Box {
            TextButton(onClick = { menu = true }) { Text(ui(R.string.embed_use_attachment)) }
            DropdownMenu(menu, onDismissRequest = { menu = false }) {
                files.forEach { file ->
                    DropdownMenuItem(
                        text = { Text(file.filename) },
                        onClick = {
                            menu = false
                            onChange(FfiEmbedMediaInput(null, file.filename, null))
                        },
                    )
                }
            }
        }
}
