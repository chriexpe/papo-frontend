package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.ChannelState
import com.papo.sdk.channelDeliveries
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.FfiChannelKind
import com.papo.sdk.generated.FfiSession

/** A lifecycle-bound SDK channel list. Header, search and navigation remain native slots. */
@Composable
internal fun ConversationChannels(
    session: FfiSession,
    onOpen: (String) -> Unit,
    onSettings: (String) -> Unit,
    modifier: Modifier = Modifier,
    header: @Composable () -> Unit = {},
    search: @Composable () -> Unit = {},
    muted: (String) -> Boolean = { false },
) {
    val owner = LocalLifecycleOwner.current
    var retry by remember(session) { mutableStateOf(0) }
    val state = remember(session, owner, retry) { ChannelState() }
    var failed by remember(state) { mutableStateOf(false) }
    var received by remember(state) { mutableStateOf(false) }
    DisposableEffect(session, owner, state) {
        val observation =
            session.channelDeliveries().collectWhileActive(
                owner,
                onFailure = {
                    state.close()
                    failed = true
                },
            ) { delivery ->
                state.apply(delivery)
                received = true
            }
        onDispose {
            observation.cancel()
            state.close()
        }
    }
    Column(modifier.fillMaxSize()) {
        header()
        search()
        if (failed) {
            Text(
                ui(R.string.conversation_unavailable),
                Modifier.padding(16.dp).testTag("channels-failed"),
                color = MaterialTheme.colorScheme.error,
            )
            TextButton(onClick = { retry++ }) { Text(ui(R.string.retry)) }
        } else if (!received) {
            CircularProgressIndicator(Modifier.padding(16.dp))
        }
        LazyColumn(
            modifier = Modifier.fillMaxWidth().weight(1f).testTag("conversation-results"),
            contentPadding = PaddingValues(start = 12.dp, end = 12.dp, bottom = 128.dp),
            verticalArrangement = Arrangement.spacedBy(LocalUiDimensions.current.contentGap),
        ) {
            if (received && state.rows.items.isEmpty() && !failed) {
                item {
                    EmptyState(
                        ui(R.string.a_little_quiet_here),
                        ui(R.string.your_text_channels_will_appear_here),
                    )
                }
            }
            items(state.rows.items, key = { it.id }) { channel ->
                if (channel.kind == FfiChannelKind.CATEGORY) {
                    Text(
                        channel.name.orEmpty().uppercase(AppLanguage.locale),
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                } else {
                    ChannelItem(channel, onOpen, onSettings, muted(channel.id))
                }
            }
        }
    }
}
