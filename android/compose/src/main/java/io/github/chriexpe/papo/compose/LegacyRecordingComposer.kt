@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import android.content.Context
import android.media.MediaRecorder
import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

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

/** Temporary caller for the legacy conversation. Remove at the E10 SDK entry switch. */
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
    RecordingBar(
        elapsedMs = elapsed.toULong() * 1000uL,
        samples = samples,
        recording = recording,
        busy = busy,
        error = error,
        onDiscard = { finish(false, false) },
        onSend = { finish(true, true) },
    )
}
