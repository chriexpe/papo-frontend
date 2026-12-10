package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.administrationChannelMoveGroup
import dev.chrisbanes.haze.hazeSource

/**
 * Original native administration presentation; shared state and commands are supplied by the
 * caller.
 */
@Composable
internal fun NativeChannelAdministrationList(
    channels: List<NativeAdministrationChannelDisplay>,
    ui: NativeAdministrationPageDisplay,
    onMove: (String, String) -> Unit,
    open: (String, String) -> Unit,
) {
    // Keep only neighbor identities; the SDK list remains the channel/order authority.
    val neighbors = buildMap {
        channels.indices
            .groupBy { index ->
                val channel = channels[index]
                administrationChannelMoveGroup(channel.kind == "category", channel.parentId)
            }
            .values
            .forEach { positions ->
                positions.forEachIndexed { index, position ->
                    put(
                        channels[position].id,
                        positions.getOrNull(index - 1)?.let { channels[it].id } to
                            positions.getOrNull(index + 1)?.let { channels[it].id },
                    )
                }
            }
    }
    val names = channels.associate { it.id to it.name }
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-channels"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(enabled = !ui.busy && ui.canSubmit, onClick = { open("New channel", "") }) {
                    Icon(Icons.Outlined.Add, null)
                    Text(ui(R.string.create_channel))
                }
                OutlinedButton(
                    enabled = !ui.busy && ui.canSubmit,
                    onClick = { open("New category", "") },
                ) {
                    Text(ui(R.string.create_category))
                }
            }
        }
        if (channels.isEmpty() && !ui.loading && ui.error.isBlank())
            item {
                AdministrationEmpty(
                    ui(R.string.no_channels_yet_create_a_text_channel_to_get_started)
                )
            }
        items(channels, key = { it.id }) { channel ->
            val (previous, next) = neighbors[channel.id] ?: (null to null)
            SettingsCard {
                SettingsLink(
                    channel.name,
                    if (channel.kind == "category") "Category"
                    else
                        listOfNotNull(
                                names[channel.parentId],
                                if (channel.kind == "voice") ui(R.string.voice_channel)
                                else ui(R.string.text_channel),
                            )
                            .joinToString(" · "),
                    when (channel.kind) {
                        "category" -> Icons.Outlined.Folder
                        "voice" -> Icons.Outlined.VolumeUp
                        else -> Icons.Outlined.Tag
                    },
                    { open("Channel/${channel.id}", "") },
                )
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 8.dp),
                    horizontalArrangement = Arrangement.End,
                ) {
                    IconButton(
                        enabled = !ui.busy && ui.canSubmit && previous != null,
                        onClick = {
                            previous?.let { onMove(channel.id, it) }
                        },
                    ) {
                        Icon(Icons.Outlined.ArrowUpward, ui(R.string.move_1_s_up, channel.name))
                    }
                    IconButton(
                        enabled = !ui.busy && ui.canSubmit && next != null,
                        onClick = {
                            next?.let { onMove(channel.id, it) }
                        },
                    ) {
                        Icon(Icons.Outlined.ArrowDownward, ui(R.string.move_1_s_down, channel.name))
                    }
                }
            }
        }
    }
}
