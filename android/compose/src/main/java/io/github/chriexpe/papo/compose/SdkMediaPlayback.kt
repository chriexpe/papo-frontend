package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.BoxScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import com.papo.sdk.generated.FfiMediaChange
import com.papo.sdk.generated.FfiMediaSource
import com.papo.sdk.sdkObservation
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.withContext

/** Images observe only their original SDK source. Native reveal and viewer actions stay with UI. */
@Composable
internal fun BoxScope.MediaImage(
    input: SdkMediaInput,
    description: String,
    onClick: (() -> Unit)? = null,
    onActions: (() -> Unit)? = null,
    onRatio: (Float) -> Unit = {},
) =
    NativeMediaImage(
        sourceKey = input,
        description = description,
        load = { sdkImageDeliveries(input) },
        onClick = onClick,
        onActions = onActions,
        onRatio = onRatio,
    )

private val imageObservation = AtomicLong()

internal fun sdkImageDeliveries(input: SdkMediaInput): Flow<Any> = channelFlow {
    if (input is SdkMediaInput.Staged) {
        send(sdkMediaImage(input))
        return@channelFlow
    }
    input as SdkMediaInput.Source
    if (
        input.source !is FfiMediaSource.UserAvatar &&
            input.source !is FfiMediaSource.WebhookAvatar &&
            input.source != FfiMediaSource.ServerIcon
    ) {
        // These representations carry immutable identities or exact revisions. Their decoded
        // bitmaps keep the existing bounded Coil reuse across rows and fullscreen handoff.
        send(sdkMediaImage(input))
        return@channelFlow
    }
    // A new observer must validate its current image even if the mutable source changed while
    // the row was absent. This identity is only a decoded-image key, never a retrieval grant.
    val observation = imageObservation.incrementAndGet()
    var revision = 0L
    val deliveries =
        input.owner.coroutineScope.async {
            if (input.owner.isRetiring) throw CancellationException("The media owner is retiring")
            sdkObservation(
                    open = { input.session.subscribeMediaChanges() },
                    next = { it.next() },
                    cancel = { it.cancel() },
                )
                .collect { change ->
                    if (
                        change is FfiMediaChange.Reset ||
                            change is FfiMediaChange.Source && change.source == input.source
                    ) {
                        send(sdkMediaImage(input, "$observation/${revision++}"))
                    }
                }
        }
    try {
        deliveries.await()
    } finally {
        withContext(NonCancellable) { deliveries.cancelAndJoin() }
    }
}

/** Uses the retained native player/controls; every range still belongs to input's exact session. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@Composable
internal fun BoxScope.PlayableMedia(
    input: SdkMediaInput,
    id: String,
    title: String,
    active: Boolean,
    activate: () -> Unit,
    audio: Boolean = false,
    poster: SdkMediaInput? = null,
    deriveVideoPoster: Boolean = false,
    waveform: WaveformState = WaveformState(),
    onVideoRatio: (Float) -> Unit = {},
    onExpand: (() -> Unit)? = null,
    videoScale: Float = 1f,
    videoPan: androidx.compose.ui.geometry.Offset = androidx.compose.ui.geometry.Offset.Zero,
    handoff: PlaybackHandle? = null,
    fullscreen: Boolean = false,
    onFullscreen: ((PlaybackHandle) -> Unit)? = null,
    onControlsVisible: (Boolean) -> Unit = {},
    viewed: Boolean = false,
) =
    NativePlayableMedia(
        sourceKey = remember(input) { input.owner to sdkMediaImage(input).identity },
        openSource = {
            if (input is SdkMediaInput.Staged) {
                val reader = input.openReader()
                NativePlaybackSource(input.uri(), sdkPinnedMediaFactory(reader)) { reader.close() }
            } else NativePlaybackSource(input.uri(), sdkMediaFactory(input))
        },
        id = id,
        title = title,
        active = active,
        activate = activate,
        audio = audio,
        poster = {
            if (deriveVideoPoster) VideoPoster(input, id, title, fallback = poster)
            else poster?.let { MediaImage(it, title) }
        },
        waveform = waveform,
        onVideoRatio = onVideoRatio,
        onExpand = onExpand,
        videoScale = videoScale,
        videoPan = videoPan,
        handoff = handoff,
        fullscreen = fullscreen,
        onFullscreen = onFullscreen,
        onControlsVisible = onControlsVisible,
        viewed = viewed,
    )
