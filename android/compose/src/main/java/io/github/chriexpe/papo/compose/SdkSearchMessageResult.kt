package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit

@Stable
private class SdkSearchHydration {
    var request: FfiDetachedMessageRequest? = null
    var source by mutableStateOf<FfiDetachedMessageSource?>(null)
    var message by mutableStateOf<FfiMessage?>(null)
    var loading by mutableStateOf(false)
    var failed by mutableStateOf(false)
    var pending by mutableStateOf(false)
    var unavailable by mutableStateOf(false)
    var attempt by mutableIntStateOf(0)
    var attempted = -1
}

/**
 * Only measured visible results hydrate, at most two native waits and one shared batch per request.
 */
@Composable
internal fun SdkSearchMessageResult(
    owner: SdkSessionOwner,
    search: FfiSearch,
    hit: FfiSearchHit,
    visible: Boolean,
    slots: Semaphore,
    members: List<FfiMemberItem>,
    onOpen: () -> Unit,
    interactions: SdkMessageInteractions,
    onProfile: (String) -> Unit,
    onExternal: (FfiExternalAuthor, FfiAvatarOwner?) -> Unit,
    onSticker: (String) -> Unit,
) {
    val view = remember(hit) { hit.snapshot() }
    DisposableEffect(view) {
        onDispose {
            view.content.close()
            view.message.close()
        }
    }
    val state = remember(owner, hit) { SdkSearchHydration() }
    val scope = rememberSdkSurfaceScope(owner)
    DisposableEffect(owner, hit, visible, state.attempt) {
        val job =
            if (
                visible &&
                    state.message == null &&
                    !state.unavailable &&
                    state.attempted != state.attempt
            )
                scope.launch {
                    state.loading = true
                    state.failed = false
                    state.pending = false
                    var finished = false
                    try {
                        slots.withPermit {
                            currentCoroutineContext().ensureActive()
                            val request =
                                state.request
                                    ?: search.hydrate(hit).also {
                                        state.request = it
                                        state.source = it.source()
                                    }
                            when (val update = request.nextBatch()) {
                                is FfiDetachedMessageUpdate.Ready -> state.message = update.message
                                FfiDetachedMessageUpdate.Pending -> state.pending = true
                                FfiDetachedMessageUpdate.Unavailable -> state.unavailable = true
                            }
                            state.attempted = state.attempt
                            finished = true
                        }
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        state.failed = true
                        state.attempted = state.attempt
                        finished = true
                    } finally {
                        state.loading = false
                        // A parked native wait cancelled by scrolling can resume the same shared
                        // request;
                        // completed bounded batches require the original explicit Continue/Retry
                        // control.
                        if (!finished) state.attempted = -1
                    }
                }
            else null
        onDispose { job?.cancel() }
    }
    val source = state.source
    val admitted = state.message
    // The observer is independent of paging. It never contributes reading or timeline rows.
    DisposableEffect(source, admitted != null) {
        val seed = state.message
        val job =
            if (source != null && seed != null)
                scope.launch {
                    var observation: FfiSourceMessageSubscription? = null
                    try {
                        observation = source.observe(seed)
                        while (true) {
                            val replacement = observation.next() ?: break
                            state.message = replacement
                        }
                        state.message = null
                        state.unavailable = true
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        state.message = null
                        state.unavailable = true
                    } finally {
                        observation?.use { it.cancel() }
                    }
                }
            else null
        onDispose { job?.cancel() }
    }
    DisposableEffect(state) {
        onDispose {
            state.request?.use { it.cancel() }
            state.source?.close()
            state.request = null
            state.source = null
        }
    }
    if (admitted != null && source != null) {
        SdkMessageResultCard(
            owner,
            admitted,
            view.channelName.orEmpty(),
            members,
            false,
            onOpen,
            { interactions.menu(admitted, { source.observe(admitted) }, result = true) },
            onProfile,
            onExternal,
            onSticker,
            { source.observe(admitted) },
            "search-hit-${view.key.messageId}",
        )
    } else
        Column(
            Modifier.fillMaxWidth()
                .padding(12.dp)
                .testTag("search-hit-${view.key.messageId}")
                .clip(RoundedCornerShape(18.dp))
                .clickable(onClick = onOpen)
                .padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(view.authorUsername ?: ui(R.string.message), fontWeight = FontWeight.SemiBold)
            Text(
                "#${view.channelName.orEmpty()}",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.primary,
            )
            Text(
                sdkSnippetText(view.message.snippet(view.content), members),
                style = MaterialTheme.typography.bodyLarge,
            )
            if (state.loading) LinearProgressIndicator(Modifier.fillMaxWidth())
            if (state.unavailable)
                Text(
                    ui(R.string.sdk_search_source_unavailable),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            else if (state.pending || state.failed)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        ui(
                            if (state.pending) R.string.sdk_search_continue_loading
                            else R.string.couldn_t_load_this_message
                        ),
                        Modifier.weight(1f),
                        style = MaterialTheme.typography.bodySmall,
                        color =
                            if (state.failed) MaterialTheme.colorScheme.error
                            else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    TextButton(onClick = { state.attempt++ }) {
                        Text(ui(if (state.pending) R.string.next else R.string.retry))
                    }
                }
        }
}
