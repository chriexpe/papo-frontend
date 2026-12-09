package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.media3.common.Player
import kotlinx.coroutines.delay

/** Audio has its own controls and never creates a video surface. */
@Composable
internal fun AudioControls(
    player: Player,
    title: String,
    waveform: WaveformState,
    id: String,
    onExpand: (() -> Unit)? = null,
) {
    var playing by remember(player) { mutableStateOf(player.isPlaying) }
    var position by remember(player) { mutableLongStateOf(0) }
    var duration by remember(player) { mutableLongStateOf(waveform.data?.durationMs ?: 0) }
    DisposableEffect(player) {
        val listener =
            object : Player.Listener {
                override fun onIsPlayingChanged(isPlaying: Boolean) {
                    playing = isPlaying
                }
            }
        player.addListener(listener)
        onDispose { player.removeListener(listener) }
    }
    LaunchedEffect(player) {
        while (true) {
            position = player.currentPosition.coerceAtLeast(0)
            duration = player.duration.takeIf { it > 0 } ?: waveform.data?.durationMs ?: 0
            delay(250)
        }
    }
    Row(
        Modifier.fillMaxSize()
            .testTag("audio-controls")
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        FilledIconButton(
            onClick = {
                if (player.isPlaying) player.pause()
                else {
                    if (player.playbackState == Player.STATE_ENDED) player.seekTo(0)
                    player.play()
                }
            },
            modifier = Modifier.size(48.dp),
        ) {
            Icon(
                if (playing) Icons.Outlined.Pause else Icons.Outlined.PlayArrow,
                if (playing) "Pause $title" else ui(R.string.play_named, title),
            )
        }
        Column(Modifier.weight(1f)) {
            Text(
                title,
                modifier =
                    Modifier.then(
                        if (onExpand != null)
                            Modifier.clickable(onClickLabel = "Open $title", onClick = onExpand)
                        else Modifier
                    ),
                maxLines = 1,
                overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                style = MaterialTheme.typography.labelMedium,
            )
            AudioWaveformSeek(
                waveform,
                if (duration > 0) position.toFloat() / duration else 0f,
                duration > 0,
                id,
                onSeek = { fraction ->
                    val target = (fraction * duration).toLong()
                    player.seekTo(target)
                    position = target
                },
                modifier = Modifier.fillMaxWidth(),
            )
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text(audioTime(position), style = MaterialTheme.typography.labelSmall)
                Text(
                    audioTime(duration),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

internal fun audioTime(milliseconds: Long): String {
    val seconds = milliseconds.coerceAtLeast(0) / 1000
    return "%d:%02d".format(seconds / 60, seconds % 60)
}
