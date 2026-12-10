package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.chrisbanes.haze.hazeSource

/**
 * Original native administration presentation; shared state and commands are supplied by the
 * caller.
 */
@Composable
internal fun NativeServerStickerAdministration(
    stickers: List<NativeAdministrationStickerDisplay>?,
    ui: NativeAdministrationPageDisplay,
    opening: Boolean,
    onPick: () -> Unit,
    onDelete: (String, () -> Unit) -> Unit,
    glyph: @Composable (NativeAdministrationStickerDisplay, Int) -> Unit,
    imageEditor: @Composable () -> Unit,
) {
    var delete by remember { mutableStateOf<String?>(null) }
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-stickers"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        item {
            Button(
                enabled = !ui.busy && ui.canSubmit && !opening,
                onClick = onPick,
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
        if (stickers?.isEmpty() == true)
            item { AdministrationEmpty(ui(R.string.no_server_stickers_yet)) }
        items(stickers.orEmpty().chunked(3), key = { it.first().id }) { row ->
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
                                glyph(sticker, 64)
                            }
                            Text(
                                ":${sticker.name}:",
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                                style = MaterialTheme.typography.labelMedium,
                            )
                            IconButton(
                                enabled = !ui.busy && ui.canSubmit,
                                onClick = { delete = sticker.id },
                            ) {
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
    imageEditor()
    delete?.let { id ->
        val sticker = stickers?.find { it.id == id }
        AdministrationDelete(
            ui(R.string.delete_named, ":${sticker?.name.orEmpty()}:"),
            ui(R.string.delete_sticker_confirmation),
            ui.busy,
            { delete = null },
            error = ui.error.takeIf(String::isNotBlank),
            confirmEnabled = ui.canSubmit,
        ) {
            onDelete(id) {
                delete = null
            }
        }
    }
}
