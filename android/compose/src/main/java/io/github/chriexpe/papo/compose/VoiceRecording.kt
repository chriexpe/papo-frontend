@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import android.content.Context
import android.media.MediaRecorder
import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/** Anchored to the left of the composer; the roll-up overlays the timeline. */
private class AudioCapture(private val context: Context) {
    private var recorder: MediaRecorder? = null
    private var file: File? = null

    @Synchronized
    fun start() {
        val output = AttachmentFiles.create(context, "m4a")
        file = output
        val input = MediaRecorder(context)
        recorder = input
        try {
            input.setAudioSource(MediaRecorder.AudioSource.MIC)
            input.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
            input.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
            input.setAudioEncodingBitRate(96_000)
            input.setAudioSamplingRate(44_100)
            input.setOutputFile(output.absolutePath)
            input.prepare()
            input.start()
        } catch (e: Exception) {
            stop(false)
            throw e
        }
    }

    @Synchronized fun amplitude(): Int = runCatching { recorder?.maxAmplitude ?: 0 }.getOrDefault(0)

    @Synchronized
    fun stop(keep: Boolean): File? {
        val input = recorder ?: return null
        recorder = null
        val output = file
        file = null
        val stopped = runCatching { input.stop() }.isSuccess
        input.release()
        return if (keep && stopped && output?.isFile == true && output.length() > 0) output
        else {
            output?.delete()
            null
        }
    }
}

/** Waveform bars are peaks measured from the active recorder, never animation fixtures. */
@Composable
internal fun RecordingComposer(
    key: String,
    model: PapoViewModel,
    onClose: () -> Unit,
    onSend: () -> Unit,
) {
    val context = LocalContext.current
    val capture = remember { AudioCapture(context.applicationContext) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var recording by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    var started by remember { mutableLongStateOf(0L) }
    var elapsed by remember { mutableLongStateOf(0L) }
    val samples = remember { mutableStateListOf<Float>() }
    val finish: (Boolean, Boolean) -> Unit = { keep, send ->
        if (!busy) {
            busy = true
            model.attachments.finishCapture(
                key,
                keep && recording,
                captureName(ui(R.string.voice_note), "m4a"),
                capture::stop,
            ) { staged ->
                onClose()
                if (staged && send) onSend()
            }
        }
    }
    val latestFinish by rememberUpdatedState(finish)
    // Leaving the recorder creates an unsent attachment rather than navigating
    // away from the conversation or silently losing the captured audio.
    BackHandler { finish(true, false) }
    LaunchedEffect(capture) {
        try {
            withContext(Dispatchers.IO) { capture.start() }
            started = SystemClock.elapsedRealtime()
            recording = true
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            error = ui(R.string.microphone_unavailable)
        }
    }
    LaunchedEffect(recording, busy) {
        while (recording && !busy) {
            elapsed = (SystemClock.elapsedRealtime() - started) / 1000
            val peak = withContext(Dispatchers.IO) { capture.amplitude() }
            samples.add(kotlin.math.sqrt(peak / 32767f).coerceIn(0f, 1f))
            if (samples.size > 96) samples.removeAt(0)
            delay(80)
        }
    }
    DisposableEffect(capture, lifecycle) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_PAUSE) latestFinish(true, false)
        }
        lifecycle.addObserver(observer)
        onDispose {
            lifecycle.removeObserver(observer)
            if (!busy) {
                busy = true
                model.attachments.finishCapture(
                    key,
                    true,
                    captureName(ui(R.string.voice_note), "m4a"),
                    capture::stop,
                ) {}
            }
        }
    }
    Row(
        Modifier.fillMaxWidth().padding(6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        IconButton(onClick = { finish(false, false) }, enabled = !busy) {
            Icon(
                Icons.Outlined.DeleteOutline,
                ui(R.string.discard_recording),
                tint = MaterialTheme.colorScheme.error,
            )
        }
        Text(
            "%d:%02d".format(elapsed / 60, elapsed % 60),
            style = MaterialTheme.typography.labelLarge,
            fontFamily = androidx.compose.ui.text.font.FontFamily.Monospace,
        )
        if (error.isNotEmpty())
            Text(
                error,
                Modifier.weight(1f),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.error,
            )
        else {
            val color = MaterialTheme.colorScheme.primary
            androidx.compose.foundation.Canvas(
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
                        androidx.compose.ui.geometry.Offset(x, size.height / 2 - half),
                        androidx.compose.ui.geometry.Offset(x, size.height / 2 + half),
                        2.dp.toPx(),
                        androidx.compose.ui.graphics.StrokeCap.Round,
                    )
                }
            }
        }
        FilledIconButton(
            onClick = { finish(true, true) },
            enabled = recording && !busy,
            modifier = Modifier.size(48.dp),
        ) {
            if (busy) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
            else Icon(Icons.Outlined.ArrowUpward, ui(R.string.send_recording))
        }
    }
}
