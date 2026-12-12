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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiEmbedFieldInput
import com.papo.sdk.generated.FfiEmbedInput
import com.papo.sdk.generated.FfiEmbedMediaInput

private val VIDEO_TYPES = listOf("video/mp4", "video/webm", "video/ogg")
private val PICTURE_TYPES = listOf("image/png", "image/jpeg", "image/webp", "image/gif")

/** One card's form, in the established order and sections. */
@Composable
internal fun EmbedForm(
    d: FfiEmbedInput,
    files: List<EmbedFile>,
    onChange: (FfiEmbedInput) -> Unit,
) {
    EmbedText(d.title, R.string.embed_title, 256) { onChange(d.copy(title = typed(it))) }
    EmbedText(d.description, R.string.embed_description, 4192, multiline = true) {
        onChange(d.copy(description = typed(it)))
    }
    EmbedText(d.url, R.string.embed_url, 2048) { onChange(d.copy(url = typed(it))) }
    EmbedText(d.color, R.string.embed_color, 7) { onChange(d.copy(color = typed(it))) }
    EmbedText(d.siteName, R.string.embed_site, 256) { onChange(d.copy(siteName = typed(it))) }
    EmbedSection(ui(R.string.embed_author_footer)) {
        EmbedText(d.author?.name, R.string.embed_author, 256) {
            onChange(d.withAuthor(name = typed(it)))
        }
        EmbedText(d.author?.url, R.string.embed_author_url, 2048) {
            onChange(d.withAuthor(url = typed(it)))
        }
        EmbedText(d.author?.iconUrl, R.string.embed_author_icon, 2048) {
            onChange(d.withAuthor(icon = typed(it)))
        }
        EmbedText(d.footer?.text, R.string.embed_footer, 2048, multiline = true) {
            onChange(d.withFooter(typed(it)))
        }
    }
    EmbedSection(ui(R.string.embed_media)) {
        Text(ui(R.string.embed_media_note), style = MaterialTheme.typography.bodySmall)
        EmbedImageInput(ui(R.string.embed_image), d.image, files) { onChange(d.copy(image = it)) }
        EmbedImageInput(ui(R.string.embed_thumbnail), d.thumbnail, files) {
            onChange(d.copy(thumbnail = it))
        }
        EmbedText(d.video?.url, R.string.embed_video, 2048) { url ->
            onChange(
                d.copy(
                    video =
                        typed(url)?.let {
                            linkedMedia(it, d.video?.mimeType ?: VIDEO_TYPES.first())
                        }
                )
            )
        }
        d.video?.let { video ->
            var menu by remember { mutableStateOf(false) }
            Box {
                OutlinedButton(onClick = { menu = true }) { Text(video.mimeType.orEmpty()) }
                DropdownMenu(menu, onDismissRequest = { menu = false }) {
                    VIDEO_TYPES.forEach { mime ->
                        DropdownMenuItem(
                            text = { Text(mime) },
                            onClick = {
                                menu = false
                                onChange(d.copy(video = video.copy(mimeType = mime)))
                            },
                        )
                    }
                }
            }
        }
    }
    val fields = d.fields.orEmpty()
    EmbedSection(ui(R.string.embed_fields, fields.size)) {
        fields.forEachIndexed { index, field ->
            ElevatedCard {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    fun update(next: FfiEmbedFieldInput) =
                        onChange(d.copy(fields = fields.toMutableList().also { it[index] = next }))
                    EmbedText(field.name, R.string.embed_field_name, 256) {
                        update(field.copy(name = it))
                    }
                    EmbedText(field.value, R.string.embed_field_value, 1024, multiline = true) {
                        update(field.copy(value = it))
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(ui(R.string.embed_field_inline), Modifier.weight(1f))
                        Switch(
                            field.inline == true,
                            onCheckedChange = { update(field.copy(inline = it)) },
                        )
                        IconButton(
                            onClick = {
                                onChange(
                                    d.copy(fields = fields.filterIndexed { i, _ -> i != index })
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
            enabled = fields.size < 25,
            onClick = { onChange(d.copy(fields = fields + FfiEmbedFieldInput("", "", false))) },
        ) {
            Text(ui(R.string.embed_add_field))
        }
    }
}

@Composable
private fun EmbedSection(title: String, content: @Composable ColumnScope.() -> Unit) {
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
private fun EmbedText(
    value: String?,
    label: Int,
    limit: Int,
    multiline: Boolean = false,
    onChange: (String) -> Unit,
) {
    val text = value.orEmpty()
    OutlinedTextField(
        text,
        onValueChange = onChange,
        label = { Text(ui(label)) },
        modifier = Modifier.fillMaxWidth().testTag("embed-field-$label"),
        singleLine = !multiline,
        minLines = if (multiline) 3 else 1,
        maxLines = if (multiline) 8 else 1,
        isError = text.scalars() > limit,
        supportingText = { if (text.isNotEmpty()) Text("${text.scalars()} / $limit") },
    )
}

@Composable
private fun EmbedImageInput(
    label: String,
    value: FfiEmbedMediaInput?,
    files: List<EmbedFile>,
    onChange: (FfiEmbedMediaInput?) -> Unit,
) {
    var menu by remember { mutableStateOf(false) }
    Text(label, style = MaterialTheme.typography.labelLarge)
    val attached = value?.attachmentName
    if (!attached.isNullOrEmpty()) {
        InputChip(
            true,
            onClick = { menu = true },
            label = { Text(attached, maxLines = 1, overflow = TextOverflow.Ellipsis) },
            trailingIcon = {
                IconButton(onClick = { onChange(null) }) {
                    Icon(Icons.Outlined.Close, ui(R.string.remove))
                }
            },
        )
    } else
        OutlinedTextField(
            value?.url.orEmpty(),
            onValueChange = { url -> onChange(typed(url)?.let { linkedMedia(it) }) },
            label = { Text(ui(R.string.embed_https_image)) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
    val choices = files.filter {
        it.mime in PICTURE_TYPES && files.count { other -> other.name == it.name } == 1
    }
    if (choices.isNotEmpty())
        Box {
            TextButton(onClick = { menu = true }) { Text(ui(R.string.embed_use_attachment)) }
            DropdownMenu(menu, onDismissRequest = { menu = false }) {
                choices.forEach { file ->
                    DropdownMenuItem(
                        text = { Text(file.shown) },
                        onClick = {
                            menu = false
                            onChange(attachedMedia(file.name, file.mime))
                        },
                    )
                }
            }
        }
}
