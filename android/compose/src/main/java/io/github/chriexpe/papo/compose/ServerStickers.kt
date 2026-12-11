@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** A sticker name the backend takes. */
private val STICKER_NAME = Regex("[A-Za-z0-9_+\\-]{1,32}")

/** A sticker name from a file's: its stem, lowercased, other characters as dashes (as before). */
private fun stickerName(file: String) =
    file
        .substringBeforeLast('.')
        .lowercase()
        .map { if (it.isLetterOrDigit() && it.code < 128 || it == '_' || it == '-') it else '-' }
        .joinToString("")
        .trim('-')
        .take(32)
        .ifBlank { "sticker" }

/**
 * The server's stickers (custom emoji), in the established grid: Add sticker frames a still picture
 * in the image editor with its name and how it will look, an animated GIF only takes a name (the
 * SDK keeps it as it is, desktop's rule), and each sticker can be deleted.
 */
@Composable
internal fun ServerStickers(scope: AccountScope, calls: AdminCalls) {
    val context = LocalContext.current
    val coroutines = rememberCoroutineScope()
    var picture by remember { mutableStateOf<EditorPicture?>(null) }
    var delete by remember { mutableStateOf<String?>(null) }
    var opening by remember { mutableStateOf(false) }
    val picker =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri == null) return@rememberLauncherForActivityResult
            opening = true
            coroutines.launch {
                try {
                    picture = scope.stagePicture(context, uri, gifAsIs = true)
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (_: AnimatedPictureException) {
                    calls.error = ui(R.string.picture_animated_unsupported)
                } catch (_: Exception) {
                    calls.error = ui(R.string.couldn_t_open_this_image)
                } finally {
                    opening = false
                }
            }
        }
    val stickers = scope.emojis.values.sortedBy { it.name.lowercase() }
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-stickers"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        item {
            Button(
                enabled = !calls.busy && !opening,
                onClick = {
                    picker.launch(arrayOf("image/png", "image/jpeg", "image/gif", "image/webp"))
                },
                modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp),
            ) {
                Icon(Icons.Outlined.AddPhotoAlternate, null)
                Spacer(Modifier.width(8.dp))
                Text(ui(R.string.add_sticker))
            }
            Text(
                ui(R.string.sticker_upload_description),
                Modifier.padding(top = 8.dp),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (opening) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
        if (stickers.isEmpty()) item { AdministrationEmpty(ui(R.string.no_server_stickers_yet)) }
        items(stickers.chunked(3), key = { it.first().id }) { row ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                row.forEach { sticker ->
                    Card(Modifier.weight(1f)) {
                        Column(
                            Modifier.fillMaxWidth().padding(8.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Box(
                                Modifier.height(80.dp).fillMaxWidth(),
                                contentAlignment = Alignment.Center,
                            ) {
                                CustomEmojiGlyph(sticker.id, ":${sticker.name}:", 64)
                            }
                            Text(
                                ":${sticker.name}:",
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                                style = MaterialTheme.typography.labelMedium,
                            )
                            IconButton(enabled = !calls.busy, onClick = { delete = sticker.id }) {
                                Icon(
                                    Icons.Outlined.DeleteOutline,
                                    ui(R.string.delete_sticker_1_s, sticker.name),
                                )
                            }
                        }
                    }
                }
                repeat(3 - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
        item {
            Text(
                ui(R.string.sticker_rename_description),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
    picture?.let { chosen ->
        var name by remember(chosen) { mutableStateOf(stickerName(chosen.name)) }
        val valid = STICKER_NAME.matches(name)
        val close = {
            picture = null
            chosen.staged.release()
        }
        suspend fun create(crop: com.papo.sdk.generated.FfiCropRect?) {
            scope.session.operations().createEmojiFromImage(name, chosen.staged, 0u, crop)
            calls.note(ui(R.string.sticker_added))
        }
        if (chosen.animatedGif)
            AnimatedStickerName(name, { name = it }, valid, onDismiss = close) {
                calls.run(ui(R.string.sticker_added), done = close) {
                    scope.session.operations().createEmojiFromImage(name, chosen.staged, 0u, null)
                }
            }
        else
            ImageEditor(
                chosen,
                ImageUse.Emoji,
                onDismiss = close,
                details = { crop, aspect ->
                    StickerDetails(scope, chosen, crop, aspect, name) { name = it }
                },
                canSave = valid,
                saveLabel = ui(R.string.save_sticker),
            ) { crop ->
                create(crop)
            }
    }
    delete?.let { id ->
        val sticker = scope.emojis[id]
        AdministrationDelete(
            ui(R.string.delete_named, ":${sticker?.name.orEmpty()}:"),
            ui(R.string.delete_sticker_confirmation),
            calls.busy,
            { delete = null },
        ) {
            calls.run(ui(R.string.sticker_deleted), done = { delete = null }) {
                scope.session.operations().deleteEmoji(id)
            }
        }
    }
}

/** A sticker's name, and how it will look in a message and in the picker (as before). */
@Composable
private fun ColumnScope.StickerDetails(
    scope: AccountScope,
    picture: EditorPicture,
    crop: CropFrame,
    aspect: Float,
    name: String,
    onName: (String) -> Unit,
) {
    val me = scope.account.userId
    val myName = scope.memberName(me).orEmpty()
    OutlinedTextField(
        name,
        onName,
        Modifier.fillMaxWidth().testTag("sticker-name"),
        label = { Text(ui(R.string.sticker_name)) },
        prefix = { Text(":") },
        suffix = { Text(":") },
        singleLine = true,
        isError = !STICKER_NAME.matches(name),
        supportingText = { Text(ui(R.string.up_to_32_letters_numbers_or)) },
    )
    SettingsCard {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(ui(R.string.in_conversation), style = MaterialTheme.typography.labelLarge)
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                UserAvatar(me, myName)
                Column {
                    Text(myName, style = MaterialTheme.typography.titleSmall)
                    CroppedPicture(
                        picture.preview,
                        crop,
                        Modifier.width(72.dp).aspectRatio(aspect),
                        pictureAspect = picture.width.toFloat() / picture.height,
                    )
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(ui(R.string.like_this))
                        CroppedPicture(
                            picture.preview,
                            crop,
                            Modifier.height(22.dp).aspectRatio(aspect),
                            pictureAspect = picture.width.toFloat() / picture.height,
                        )
                    }
                }
            }
            Text(ui(R.string.in_the_picker), style = MaterialTheme.typography.labelLarge)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                CroppedPicture(
                    picture.preview,
                    crop,
                    Modifier.width(48.dp).aspectRatio(aspect).clip(RoundedCornerShape(10.dp)),
                    pictureAspect = picture.width.toFloat() / picture.height,
                )
                Text(
                    ":$name:",
                    Modifier.align(Alignment.CenterVertically),
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
    }
}

/** An animated GIF sticker: it goes as it is, so only its name is asked for. */
@Composable
private fun AnimatedStickerName(
    name: String,
    onName: (String) -> Unit,
    valid: Boolean,
    onDismiss: () -> Unit,
    onSave: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(ui(R.string.new_sticker)) },
        text = {
            OutlinedTextField(
                name,
                onName,
                Modifier.fillMaxWidth(),
                label = { Text(ui(R.string.sticker_name)) },
                prefix = { Text(":") },
                suffix = { Text(":") },
                singleLine = true,
                isError = !valid,
                supportingText = { Text(ui(R.string.up_to_32_letters_numbers_or)) },
            )
        },
        confirmButton = {
            TextButton(enabled = valid, onClick = onSave) { Text(ui(R.string.save_sticker)) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(ui(R.string.cancel)) } },
    )
}
