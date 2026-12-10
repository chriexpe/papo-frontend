package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp

/** Desktop's offline sample model in the original Android shell; no SDK client is opened. */
@Composable
internal fun SdkExploreDemo(onBack: () -> Unit, onServers: () -> Unit) {
    var tab by rememberSaveable { mutableStateOf("Chats") }
    var channelKey by rememberSaveable { mutableStateOf<String?>(null) }
    var feedback by remember { mutableStateOf<Int?>(null) }
    var revealing by remember { mutableStateOf(false) }
    val nowMs = rememberSaveable { System.currentTimeMillis() }
    val nativeViews = rememberSaveableStateHolder()
    val channel = exploreChannels.firstOrNull { it.key == channelKey }
    fun gap() {
        feedback = R.string.sdk_explore_action_gap
    }
    fun closeConversation() {
        channelKey = null
        revealing = false
    }
    BackHandler {
        if (channel != null) closeConversation()
        else if (tab != "Chats") tab = "Chats" else onBack()
    }
    Box(
        Modifier.fillMaxSize()
            .background(MaterialTheme.colorScheme.background)
            .testTag("explore-demo")
    ) {
        if (channel == null || revealing) {
            nativeViews.SaveableStateProvider("list/$tab") {
                SdkExploreList(
                    direct = tab == "Direct",
                    onOpen = { channelKey = it.key },
                    onUnavailable = ::gap,
                )
            }
            FloatingNavigation(
                tab,
                onSelect = { next ->
                    if (next == "Servers") onServers() else tab = next
                },
                Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(16.dp),
            )
        }
        if (channel != null)
            nativeViews.SaveableStateProvider(channel.id) {
                SdkExploreConversation(
                    channel,
                    nowMs,
                    ::closeConversation,
                    { revealing = it },
                    ::gap,
                )
            }
        feedback?.let { message ->
            FeedbackPill(
                ui(message),
                { feedback = null },
                Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(12.dp),
            )
        }
    }
}
