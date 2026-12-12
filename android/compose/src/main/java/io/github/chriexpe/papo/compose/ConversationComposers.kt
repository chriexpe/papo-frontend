package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

/**
 * The composers of the conversations that have one, one per account and conversation, kept past the
 * screen (and the Activity) that showed them so a late copy, settlement or recording reaches the
 * same editor and the same ordered writer. Main thread only.
 */
internal object ConversationComposers {
    private val work = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val held = mutableMapOf<String, ConversationComposer>()

    fun attach(scope: AccountScope, channelId: String): ConversationComposer {
        val key = "${scope.account.serverId}/${scope.account.userId}/$channelId"
        val existing = held[key]
        if (existing != null && existing.session.isClosed()) held.remove(key)
        val composer =
            held[key]
                ?: ConversationComposer(scope.session, channelId, work) { retired ->
                        if (held[key] === retired) held.remove(key)
                    }
                    .also { held[key] = it }
        composer.attach()
        return composer
    }
}

@Composable
internal fun rememberConversationComposer(scope: AccountScope, channelId: String) =
    remember(scope, channelId) { ConversationComposers.attach(scope, channelId) }
        .also { composer -> DisposableEffect(composer) { onDispose { composer.detach() } } }
