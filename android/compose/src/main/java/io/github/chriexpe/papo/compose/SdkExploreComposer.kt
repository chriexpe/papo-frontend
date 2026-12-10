package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp

/**
 * Native editor view state only. Sample actions never enqueue a message or create a draft store.
 */
@Composable
internal fun SdkExploreComposer(channel: ExploreChannel, onUnavailable: () -> Unit) {
    var draft by
        rememberSaveable(channel.id, stateSaver = ComposerDraft.Saver) {
            mutableStateOf(ComposerDraft())
        }
    var error by remember { mutableStateOf(false) }
    val analysis = remember(draft) { draft.sdkAnalysis() }
    val preview = remember(analysis) { analysis.nativePreview() }
    val dimensions = LocalUiDimensions.current
    val appearance = LocalClientPreferences.current
    fun send() {
        error = true
    }
    Column {
        if (error)
            Text(
                ui(R.string.sdk_explore_send_gap),
                Modifier.padding(horizontal = dimensions.floatingPadding, vertical = 8.dp)
                    .testTag("explore-send-gap"),
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodySmall,
            )
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(dimensions.composerGap),
            verticalAlignment = Alignment.Bottom,
        ) {
            NativeAttachmentActions(
                true,
                onUnavailable,
                onUnavailable,
                onUnavailable,
                onUnavailable,
            )
            GlassPill(Modifier.weight(1f), radius = 28) {
                AdaptiveComposer(
                    draft,
                    markdown = preview,
                    editor = { modifier, markdown ->
                        NativeComposerInput(
                            draft,
                            channel,
                            ui(
                                R.string.message_to,
                                if (channel.direct) channel.name else "#${channel.name}",
                            ),
                            onChange = { draft = it },
                            stickers = emptyList(),
                            markdown = markdown,
                            highlightEveryone = false,
                            loadDrawable = { _, _ -> null },
                            modifier = modifier,
                            animationsAllowed = appearance.animations,
                            onSubmit = if (appearance.enterToSend) ::send else null,
                        )
                    },
                    actions = {
                        IconButton(onClick = onUnavailable, modifier = Modifier.size(48.dp)) {
                            Icon(
                                Icons.Outlined.SentimentSatisfiedAlt,
                                ui(R.string.emoji_and_stickers),
                                Modifier.size(22.dp),
                            )
                        }
                        IconButton(onClick = onUnavailable, modifier = Modifier.size(48.dp)) {
                            Icon(
                                Icons.Outlined.GifBox,
                                ui(R.string.gif_picker),
                                Modifier.size(24.dp),
                            )
                        }
                        ComposerSendButton(
                            draft.text.isNotBlank(),
                            true,
                            false,
                            ::send,
                            onUnavailable,
                        )
                    },
                )
            }
        }
    }
}
