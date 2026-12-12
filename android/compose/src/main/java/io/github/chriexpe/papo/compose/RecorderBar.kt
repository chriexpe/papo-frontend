package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ArrowUpward
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner

/** The quietest level a bar shows, in dBov (desktop's meter floor): at or under it, a flat bar. */
private const val FLOOR_DBOV = -60f

/** How much of a bar's height [levelDbov] fills: none at the floor, all of it at 0 dBov. */
internal fun levelShare(levelDbov: Byte): Float =
    ((levelDbov - FLOOR_DBOV) / -FLOOR_DBOV).coerceIn(0f, 1f)

/**
 * The composer while a voice message records, in the established layout: Discard, the time, the
 * microphone's levels as the SDK measures them (newest at the right), and Send, which stops the
 * recording and sends the message once the file is in. Back, or the app going to the background,
 * stops and keeps the recording in the tray unsent.
 */
@Composable
internal fun RecorderBar(recorder: VoiceRecorder, shown: RecorderShown, onSent: () -> Unit) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    BackHandler { recorder.stop() }
    DisposableEffect(recorder, lifecycle) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_PAUSE) recorder.stop()
        }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer) }
    }
    val elapsedMs =
        when (shown) {
            is RecorderShown.Recording -> shown.elapsedMs
            is RecorderShown.Finishing -> shown.elapsedMs
            RecorderShown.Starting -> 0L
        }
    val seconds = elapsedMs / 1000
    val finishing = shown is RecorderShown.Finishing
    Row(
        Modifier.fillMaxWidth().padding(6.dp).testTag("voice-recorder"),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        IconButton(onClick = recorder::discard, enabled = !finishing) {
            Icon(
                Icons.Outlined.DeleteOutline,
                ui(R.string.discard_recording),
                tint = MaterialTheme.colorScheme.error,
            )
        }
        Text(
            "%d:%02d".format(seconds / 60, seconds % 60),
            style = MaterialTheme.typography.labelLarge,
            fontFamily = FontFamily.Monospace,
        )
        val levels = (shown as? RecorderShown.Recording)?.levels.orEmpty()
        val color = MaterialTheme.colorScheme.primary
        Canvas(
            Modifier.weight(1f).height(28.dp).semantics {
                contentDescription = ui(R.string.live_microphone_waveform)
            }
        ) {
            val gap = 4.dp.toPx()
            val count = (size.width / gap).toInt().coerceAtLeast(1)
            val visible = levels.takeLast(count)
            visible.forEachIndexed { index, level ->
                val x = size.width - (visible.size - index) * gap + gap / 2
                val half = (levelShare(level) * size.height / 2).coerceAtLeast(1.dp.toPx())
                drawLine(
                    color,
                    Offset(x, size.height / 2 - half),
                    Offset(x, size.height / 2 + half),
                    2.dp.toPx(),
                    StrokeCap.Round,
                )
            }
        }
        FilledIconButton(
            onClick = { recorder.stop(onSent) },
            enabled = shown is RecorderShown.Recording,
            modifier = Modifier.size(48.dp),
        ) {
            if (finishing) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
            else Icon(Icons.Outlined.ArrowUpward, ui(R.string.send_recording))
        }
    }
}
