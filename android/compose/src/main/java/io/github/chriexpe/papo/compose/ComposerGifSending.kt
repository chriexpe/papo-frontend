package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiMessageTarget
import com.papo.sdk.generated.FfiOperationKind
import com.papo.sdk.generated.FfiOutgoingMessage
import com.papo.sdk.generated.gifMessage
import java.util.UUID
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.launch

/**
 * Sends a picked GIF at once as its own message, as a reply when one is open; the text being
 * written stays. A provider's GIF goes as its link, which the server makes a GIF embed; one of this
 * account's own GIFs goes as the attachment the SDK makes of its copy. The SDK queues it.
 */
internal fun ConversationComposer.sendGif(choice: PickedGif, onQueued: () -> Unit) {
    val replying = reply
    replyTo(null)
    scope.work.launch {
        try {
            val message =
                when (choice) {
                    is PickedGif.Provider -> gifMessage(choice.gif)
                    is PickedGif.Owned ->
                        FfiOutgoingMessage(
                            "",
                            null,
                            emptyList(),
                            listOf(scope.session.selectOwnedGif(choice.gif.id)),
                            null,
                            emptyList(),
                        )
                }
            scope.session
                .outgoing()
                .enqueue(
                    channelId,
                    UUID.randomUUID().toString(),
                    FfiOperationKind.Message(
                        message.copy(replyTo = replying?.let { FfiMessageTarget.Remote(it) })
                    ),
                    nowMicros(),
                )
            onQueued()
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            note(ui(R.string.couldn_t_attach_this_gif))
            // The reply stays open for another try, unless another was chosen meanwhile.
            if (reply == null) replyTo(replying)
        }
    }
}
