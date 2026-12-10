package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation

/** Activity expiry and typing membership are shared; native code only supplies display names. */
@Composable
internal fun SdkTyping(session: FfiSession, channelId: String, members: List<FfiMemberItem>) {
    var people by remember(session, channelId) { mutableStateOf(emptyList<FfiTypingItem>()) }
    val owner = LocalLifecycleOwner.current
    DisposableEffect(session, channelId, owner) {
        val job =
            sdkObservation(
                    open = { session.observeActivity() },
                    initial = { it.snapshot() },
                    next = { it.next() },
                    cancel = { it.cancel() },
                )
                .collectWhileActive(owner, onFailure = { people = emptyList() }) { snapshot ->
                    snapshot.use {
                        people =
                            it.view(emptyList())
                                .typing
                                .firstOrNull { it.channelId == channelId }
                                ?.people
                                .orEmpty()
                    }
                }
        onDispose { job.cancel() }
    }
    val names = people.map { typing ->
        members.firstOrNull { it.id == typing.userId }?.displayName() ?: ui(R.string.unknown)
    }
    TypingIndicator(names, people.singleOrNull()?.phrase.orEmpty())
}
