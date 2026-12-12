package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import com.papo.sdk.generated.FfiAccountId
import com.papo.sdk.generated.FfiSession
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

/**
 * The composers of the conversations opened in each account session, one per conversation, kept for
 * as long as the session so a draft always has the same single writer and late work (a copy, a
 * settlement, a recording) reaches the editor that started it, whatever happened to the screen or
 * the Activity. A closed session's composers go with it. Main thread only.
 */
internal object ConversationComposers {
    private val work = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    // By account and conversation: each screen lifts its own wrapper of the same session, so the
    // wrapper itself is no key.
    private val held = mutableMapOf<Pair<FfiAccountId, String>, ConversationComposer>()

    fun of(session: FfiSession, channelId: String): ConversationComposer {
        held.entries.removeAll { (_, composer) ->
            composer.session.isClosed().also { closed -> if (closed) composer.closed() }
        }
        return held.getOrPut(session.account() to channelId) {
            ConversationComposer(session, channelId, work)
        }
    }
}

@Composable
internal fun rememberConversationComposer(scope: AccountScope, channelId: String) =
    remember(scope, channelId) { ConversationComposers.of(scope.session, channelId) }
        .also { composer ->
            DisposableEffect(composer) {
                composer.shown()
                onDispose { composer.hidden() }
            }
        }
