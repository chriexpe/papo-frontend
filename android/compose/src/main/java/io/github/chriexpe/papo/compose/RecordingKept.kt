package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiAttachmentPayload
import com.papo.sdk.generated.FfiDraftBody
import com.papo.sdk.generated.FfiOutgoingMessage
import com.papo.sdk.generated.FfiRecording
import com.papo.sdk.generated.FfiRecordingState
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

/** Outlives screens: it ends with the process, and every job in it ends on its own. */
private val detachedWork = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

/**
 * A recording that was asked to stop and be kept, after the screen that followed it went away (the
 * Activity was recreated): the SDK finishes it, and the file lands in the conversation's durable
 * draft as one more attachment, unsent, as it would have in the tray. An account the SDK has
 * closed, or a recording it discards or fails, leaves nothing.
 */
internal fun keepAfterScreen(started: FfiRecording, scope: AccountScope, channelId: String) {
    detachedWork.launch {
        val states = started.subscribe()
        try {
            var state: FfiRecordingState? = started.state()
            while (state != null) {
                when (state) {
                    is FfiRecordingState.Completed -> {
                        if (!scope.session.isClosed()) addToDraft(scope, channelId, state)
                        return@launch
                    }
                    is FfiRecordingState.Discarded,
                    is FfiRecordingState.Failed -> return@launch
                    else -> state = states.next()
                }
            }
        } catch (_: Exception) {
            // The recording could not be followed to its end; nothing is kept.
        } finally {
            states.cancel()
            started.release()
        }
    }
}

private suspend fun addToDraft(
    scope: AccountScope,
    channelId: String,
    done: FfiRecordingState.Completed,
) {
    // The conversation's last composer may still be saving what it had.
    scope.composerWork[channelId]?.join()
    val composer = scope.session.composer(channelId)
    val stored = composer.load()
    val body =
        stored?.body
            ?: FfiDraftBody(
                FfiOutgoingMessage("", null, emptyList(), emptyList(), null, emptyList()),
                emptyList(),
            )
    val file =
        ComposerTile(
                UUID.randomUUID().toString(),
                done.name,
                mimeOf(done.name),
                done.staged.sizeBytes().toLong(),
                null,
                FfiAttachmentPayload.Staged(done.staged),
            )
            .outgoing()
    val next = body.copy(message = body.message.copy(attachments = body.message.attachments + file))
    composer.captureSave(1uL, next).save(nowMicros())
}
