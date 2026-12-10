package io.github.chriexpe.papo.compose

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ArrowUpward
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * Existing recorder controls and measured peaks; elapsed time and levels belong to the recorder.
 */
@Composable
internal fun RecordingBar(
    elapsedMs: ULong,
    samples: List<Float>,
    recording: Boolean,
    busy: Boolean,
    error: String,
    onDiscard: () -> Unit,
    onSend: () -> Unit,
    status: String = "",
) {
    val seconds = elapsedMs / 1000u
    Row(
        Modifier.fillMaxWidth().padding(6.dp).testTag("recording-composer"),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        IconButton(onClick = onDiscard, enabled = !busy) {
            Icon(
                Icons.Outlined.DeleteOutline,
                ui(R.string.discard_recording),
                tint = MaterialTheme.colorScheme.error,
            )
        }
        Text(
            "${seconds / 60u}:${(seconds % 60u).toString().padStart(2, '0')}",
            style = MaterialTheme.typography.labelLarge,
            fontFamily = FontFamily.Monospace,
        )
        if (error.isNotEmpty() || status.isNotEmpty()) {
            Text(
                error.ifEmpty { status },
                Modifier.weight(1f),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.labelSmall,
                color =
                    if (error.isNotEmpty()) MaterialTheme.colorScheme.error
                    else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        } else {
            val color = MaterialTheme.colorScheme.primary
            Canvas(
                Modifier.weight(1f).height(28.dp).semantics {
                    contentDescription = ui(R.string.live_microphone_waveform)
                }
            ) {
                val gap = 4.dp.toPx()
                val count = (size.width / gap).toInt().coerceAtLeast(1)
                val visible = samples.takeLast(count)
                visible.forEachIndexed { index, level ->
                    val x = size.width - (visible.size - index) * gap + gap / 2
                    val half = (level * size.height / 2).coerceAtLeast(1.dp.toPx())
                    drawLine(
                        color,
                        Offset(x, size.height / 2 - half),
                        Offset(x, size.height / 2 + half),
                        2.dp.toPx(),
                        StrokeCap.Round,
                    )
                }
            }
        }
        FilledIconButton(
            onClick = onSend,
            enabled = recording && !busy,
            modifier = Modifier.size(48.dp),
        ) {
            if (busy) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
            else Icon(Icons.Outlined.ArrowUpward, ui(R.string.send_recording))
        }
    }
}
