package io.github.chriexpe.papo.compose

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import androidx.activity.compose.BackHandler
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.viewModelScope
import com.papo.sdk.generated.*
import java.io.IOException
import java.time.LocalDateTime
import kotlin.math.pow
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Native permission/focus and existing recording controls. The exact SDK recorder owns microphone
 * arbitration, encoded bytes and staging; no local recording file or elapsed-time poll is created.
 * The original composer joins this recording before its final draft save. onReady transfers the
 * completed attachment synchronously, including when this view has left its conversation.
 */
@Composable
internal fun SdkRecordingComposer(
    model: SdkComposerViewModel,
    onClose: () -> Unit,
    onReady: (FfiOutgoingAttachment, Boolean) -> Unit,
    maxBytes: ULong = ULong.MAX_VALUE,
    settings: FfiRecorderSettings = defaultRecorderSettings(),
) {
    val session = model.session
    val channelId = model.channelId
    val scope = model.viewModelScope
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var owner by remember(session, channelId) { mutableStateOf<FfiRecording?>(null) }
    var state by
        remember(session, channelId) {
            mutableStateOf<FfiRecordingState>(FfiRecordingState.Starting)
        }
    var stopping by remember(session, channelId) { mutableStateOf(false) }
    var keepResult by remember(session, channelId) { mutableStateOf(true) }
    var sendRequested by remember(session, channelId) { mutableStateOf(false) }
    var error by remember(session, channelId) { mutableStateOf("") }
    val finish: (Boolean, Boolean) -> Unit = { keep, send ->
        if (owner == null && error.isNotEmpty()) onClose()
        else if (!stopping) {
            keepResult = keep
            sendRequested = send
            stopping = true
            try {
                owner?.let { if (keep) it.stop() else it.cancel() }
            } catch (failure: Exception) {
                error = recordingError(failure)
            }
        }
    }
    val latestFinish by rememberUpdatedState(finish)
    BackHandler { finish(true, false) }
    DisposableEffect(lifecycle, session, channelId) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_PAUSE) latestFinish(true, false)
        }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer) }
    }
    DisposableEffect(scope, session, channelId) {
        val job = scope.launch {
            val audio = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
            val focus =
                AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE)
                    .setAudioAttributes(
                        AudioAttributes.Builder()
                            .setUsage(AudioAttributes.USAGE_VOICE_COMMUNICATION)
                            .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                            .build()
                    )
                    .setOnAudioFocusChangeListener(
                        { change ->
                            if (change != AudioManager.AUDIOFOCUS_GAIN) latestFinish(true, false)
                        },
                        Handler(Looper.getMainLooper()),
                    )
                    .build()
            var focused = false
            var recording: FfiRecording? = null
            var terminal: FfiRecordingState? = null
            var observer: FfiRecordingSubscription? = null
            try {
                if (
                    ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) !=
                        PackageManager.PERMISSION_GRANTED
                ) {
                    error = ui(R.string.microphone_permission_description)
                    return@launch
                }
                if (stopping || model.owner.isRetiring) return@launch
                val now = LocalDateTime.now()
                val request =
                    FfiRecordingRequest(
                        FfiLocalDateTime(
                            now.year,
                            now.monthValue.toUInt(),
                            now.dayOfMonth.toUInt(),
                            now.hour.toUInt(),
                            now.minute.toUInt(),
                            now.second.toUInt(),
                        ),
                        maxBytes,
                        settings,
                    )
                // Retain the admitted owner even if cancellation wins the IO dispatch return.
                withContext(Dispatchers.IO) { recording = session.recordVoice(channelId, request) }
                val active = checkNotNull(recording)
                owner = active
                if (stopping) {
                    if (keepResult) active.stop() else active.cancel()
                    return@launch
                }
                // Ask the SDK first: a refused second recorder must not steal focus from the
                // original microphone owner. A native focus refusal discards and drains this
                // admission.
                focused = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
                if (!focused) {
                    keepResult = false
                    error = ui(R.string.sdk_recording_busy)
                    return@launch
                }
                val subscription = active.subscribe()
                observer = subscription
                while (terminal == null) {
                    val next =
                        subscription.next() ?: throw IOException("Recording observation closed")
                    if (next.isTerminal()) terminal = next else state = next
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                error = recordingError(failure)
            } finally {
                withContext(NonCancellable) {
                    try {
                        observer?.let {
                            try {
                                it.cancel()
                            } finally {
                                it.close()
                            }
                        }
                        val active = recording
                        if (active != null && terminal == null) {
                            if (keepResult) active.stop() else active.cancel()
                            // A cancelled single-pull observer cannot be reused. This new
                            // observer's
                            // initial image is atomic; terminal is published after actual device
                            // drain.
                            terminal = active.awaitRecordingTerminal()
                        }
                    } finally {
                        owner = null
                        try {
                            recording?.close()
                        } finally {
                            // An interrupted wait is never evidence that the microphone was
                            // released.
                            if (focused && (recording == null || terminal != null))
                                audio.abandonAudioFocusRequest(focus)
                        }
                    }
                    when (val result = terminal) {
                        is FfiRecordingState.Completed -> {
                            if (keepResult) {
                                val attachment =
                                    FfiOutgoingAttachment(
                                        result.name,
                                        FfiAttachmentPayload.Staged(result.staged),
                                        defaultAttachmentEdit(),
                                        false,
                                    )
                                // The original retained composer adopts synchronously on
                                // invocation.
                                onReady(attachment, sendRequested)
                            } else result.staged.use { it.release() }
                            onClose()
                        }
                        is FfiRecordingState.Discarded -> {
                            state = result
                            stopping = false
                            if (error.isEmpty()) onClose()
                        }
                        is FfiRecordingState.Failed -> {
                            state = result
                            stopping = false
                            error = recordingFailure(result.reason)
                        }
                        else -> if (stopping && recording == null) onClose()
                    }
                }
            }
        }
        onDispose { job.cancel() }
    }
    val elapsedMs =
        when (val current = state) {
            is FfiRecordingState.Recording -> current.elapsedMs
            is FfiRecordingState.Finishing -> current.elapsedMs
            else -> 0uL
        }
    val samples =
        (state as? FfiRecordingState.Recording)?.levels.orEmpty().map {
            if (it <= -127) 0f else 10f.pow(it.toFloat() / 20).coerceIn(0f, 1f)
        }
    RecordingBar(
        elapsedMs,
        samples,
        recording = state is FfiRecordingState.Recording && error.isEmpty(),
        busy = stopping || state is FfiRecordingState.Finishing,
        error = error,
        status =
            when {
                stopping || state is FfiRecordingState.Finishing ->
                    ui(R.string.sdk_recording_finishing)
                state is FfiRecordingState.Starting -> ui(R.string.sdk_recording_starting)
                else -> ""
            },
        onDiscard = { finish(false, false) },
        onSend = { finish(true, true) },
    )
}

/** Wait on the exact native owner; completion means the microphone lease has actually drained. */
internal suspend fun FfiRecording.awaitRecordingTerminal(): FfiRecordingState {
    val observer = subscribe()
    try {
        while (true) {
            val state = observer.next() ?: throw IOException("Recording observation closed")
            if (state.isTerminal()) return state
        }
    } finally {
        try {
            observer.cancel()
        } finally {
            observer.close()
        }
    }
}

private fun FfiRecordingState.isTerminal() =
    this is FfiRecordingState.Completed ||
        this is FfiRecordingState.Discarded ||
        this is FfiRecordingState.Failed

internal fun defaultRecorderSettings(): FfiRecorderSettings =
    defaultCallSettings().let {
        FfiRecorderSettings(it.inputVolumePercent, it.noiseSuppression, it.noiseSuppressionLevel)
    }

private fun recordingError(failure: Throwable) =
    ui(
        when (failure) {
            is FfiRecordingException.InCall -> R.string.sdk_recording_in_call
            is FfiRecordingException.AlreadyRecording -> R.string.sdk_recording_busy
            is FfiRecordingException.NoRoom -> R.string.sdk_recording_no_room
            is FfiRecordingException.Unavailable,
            is SecurityException -> R.string.microphone_unavailable
            else -> R.string.sdk_recording_failed
        }
    )

private fun recordingFailure(failure: FfiRecordingFailure) =
    ui(
        when (failure) {
            FfiRecordingFailure.MICROPHONE_UNAVAILABLE -> R.string.microphone_unavailable
            FfiRecordingFailure.MICROPHONE_BUSY -> R.string.sdk_recording_busy
            else -> R.string.sdk_recording_failed
        }
    )
