package io.github.chriexpe.papo.compose

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.papo.sdk.generated.FfiDiscardReason
import com.papo.sdk.generated.FfiLocalDateTime
import com.papo.sdk.generated.FfiNoiseSuppressionLevel
import com.papo.sdk.generated.FfiRecorderSettings
import com.papo.sdk.generated.FfiRecording
import com.papo.sdk.generated.FfiRecordingEnd
import com.papo.sdk.generated.FfiRecordingException
import com.papo.sdk.generated.FfiRecordingFailure
import com.papo.sdk.generated.FfiRecordingRequest
import com.papo.sdk.generated.FfiRecordingState
import java.time.LocalDateTime
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/**
 * The backend's limit for one message's files together, which the SDK also holds (its
 * `MAX_MESSAGE_ATTACHMENT_BYTES`, not in the FFI): a recording may take what the tray leaves.
 */
private const val MESSAGE_FILES_BYTES = 100L * 1024 * 1024

/**
 * The SDK's call defaults (`AudioProcessing::default`, full input volume): Android has no voice
 * settings page yet, and desktop records with the call's settings.
 */
private val RECORDER_SETTINGS = FfiRecorderSettings(100u, true, FfiNoiseSuppressionLevel.LOW)

/** What the recorder bar shows while a recording runs. */
internal sealed interface RecorderShown {
    /** Asked for; the microphone is opening. */
    data object Starting : RecorderShown

    /** Recording: its length, and the latest levels in dBov, oldest first. */
    data class Recording(val elapsedMs: Long, val levels: List<Byte>) : RecorderShown

    /** Stopped; the SDK is writing the file. */
    data class Finishing(val elapsedMs: Long) : RecorderShown
}

/**
 * One conversation's voice recording (desktop's recorder): the SDK owns the microphone, the file
 * and its limits (`recordVoice`); this owns what the bar shows and where the result lands. Stop
 * keeps the recording as an audio file in this conversation's tray, sent at once when stopped with
 * Send; Discard drops it. A failure or refusal shows under the composer in desktop's words.
 */
internal class VoiceRecorder(private val composer: ConversationComposer) {
    /** Null while nothing records. */
    var shown by mutableStateOf<RecorderShown?>(null)
        private set

    private var recording: FfiRecording? = null
    private var sendWhenDone: (() -> Unit)? = null

    // Stop was asked for: the recording is to be kept, not dropped.
    private var keeping = false

    /** Starts recording for this conversation; nothing happens while one already runs. */
    fun start() {
        if (shown != null) return
        val held = composer.tiles.sumOf { it.sizeBytes.coerceAtLeast(0) }
        val request =
            FfiRecordingRequest(
                localNow(),
                (MESSAGE_FILES_BYTES - held).coerceAtLeast(0).toULong(),
                RECORDER_SETTINGS,
            )
        val started =
            try {
                composer.scope.session.recordVoice(composer.channelId, request)
            } catch (refused: FfiRecordingException) {
                refusalWords(refused)?.let(composer::note)
                return
            } catch (_: Exception) {
                composer.note(ui(R.string.record_lost))
                return
            }
        recording = started
        keeping = false
        sendWhenDone = null
        shown = RecorderShown.Starting
        follow(started, MESSAGE_FILES_BYTES - held)
    }

    /** Stops and keeps what was recorded; with [onSent], the message goes once the file is in. */
    fun stop(onSent: (() -> Unit)? = null) {
        val running = recording ?: return
        if (onSent != null) sendWhenDone = onSent
        keeping = true
        running.stop()
    }

    /** Drops the recording. */
    fun discard() {
        recording?.cancel()
    }

    private fun follow(started: FfiRecording, budgetBytes: Long) {
        composer.scope.work.launch {
            val states = started.subscribe()
            try {
                var state: FfiRecordingState? = started.state()
                while (state != null && !ended(state, budgetBytes)) state = states.next()
            } catch (cancellation: CancellationException) {
                // The screen went away. A recording asked to stop and be kept still lands in this
                // conversation's draft; only one that was not, or whose account ended, is dropped.
                if (keeping && !composer.scope.session.isClosed()) {
                    keepAfterScreen(started, composer.scope, composer.channelId)
                    states.cancel()
                    return@launch
                }
                started.cancel()
                throw cancellation
            } catch (_: Exception) {
                composer.note(ui(R.string.record_lost))
            } finally {
                states.cancel()
                if (recording === started) {
                    recording = null
                    shown = null
                }
                started.release()
            }
        }
    }

    /** Shows [state]; true once the recording has ended, its result handed on. */
    private fun ended(state: FfiRecordingState, budgetBytes: Long): Boolean {
        when (state) {
            is FfiRecordingState.Starting -> shown = RecorderShown.Starting
            is FfiRecordingState.Recording ->
                shown = RecorderShown.Recording(state.elapsedMs.toLong(), state.levels)
            is FfiRecordingState.Finishing ->
                shown = RecorderShown.Finishing(state.elapsedMs.toLong())
            is FfiRecordingState.Completed -> {
                composer.addRecording(state.staged, state.name)
                when (state.ended) {
                    FfiRecordingEnd.LIMIT_REACHED ->
                        composer.note(ui(R.string.record_limit, attachmentSize(budgetBytes)))
                    FfiRecordingEnd.MICROPHONE_TAKEN -> composer.note(ui(R.string.record_call_took))
                    else -> {}
                }
                val send = sendWhenDone
                sendWhenDone = null
                if (send != null) composer.send(send)
                return true
            }
            is FfiRecordingState.Discarded -> {
                if (state.reason == FfiDiscardReason.EMPTY) composer.note(ui(R.string.record_empty))
                return true
            }
            is FfiRecordingState.Failed -> {
                composer.note(failureWords(state.reason))
                return true
            }
        }
        return false
    }
}

private fun localNow(): FfiLocalDateTime {
    val now = LocalDateTime.now()
    return FfiLocalDateTime(
        now.year,
        now.monthValue.toUInt(),
        now.dayOfMonth.toUInt(),
        now.hour.toUInt(),
        now.minute.toUInt(),
        now.second.toUInt(),
    )
}

/** Desktop's words for a start the SDK refused; none when the account closed. */
private fun refusalWords(refused: FfiRecordingException): String? =
    when (refused) {
        is FfiRecordingException.InCall -> ui(R.string.record_in_call)
        is FfiRecordingException.Unavailable -> ui(R.string.record_unsupported)
        is FfiRecordingException.AlreadyRecording -> ui(R.string.record_still_finishing)
        is FfiRecordingException.NoRoom ->
            ui(R.string.attach_too_much_together, attachmentSize(MESSAGE_FILES_BYTES))
        else -> null
    }

/** Desktop's words for a recording that failed. */
private fun failureWords(failure: FfiRecordingFailure): String =
    when (failure) {
        FfiRecordingFailure.MICROPHONE_UNAVAILABLE -> ui(R.string.record_no_microphone)
        FfiRecordingFailure.MICROPHONE_BUSY -> ui(R.string.record_microphone_busy)
        FfiRecordingFailure.DEVICE_FAILED -> ui(R.string.record_device_failed)
        FfiRecordingFailure.UNSUPPORTED -> ui(R.string.record_unsupported)
        else -> ui(R.string.record_lost)
    }
