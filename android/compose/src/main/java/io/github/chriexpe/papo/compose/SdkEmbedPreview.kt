package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.PlayArrow
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*

/** Shared card anatomy supplies every field and relay; native presentation never scrapes a page. */
@Composable
internal fun SdkEmbedPreview(
    session: FfiSession,
    preview: FfiLinkPreview,
    onOpen: (SdkMessageMediaItem) -> Unit,
    onActions: () -> Unit,
) {
    when (preview) {
        is FfiLinkPreview.Media ->
            SdkMediaTile(
                session,
                preview.picture.mediaItem(preview.title ?: ui(R.string.image_preview)),
                onOpen,
                onActions,
            )
        is FfiLinkPreview.Card -> {
            val card = remember(preview.card) { preview.card.snapshot() }
            DisposableEffect(card) {
                onDispose {
                    (card.video as? FfiCardVideo.Provider)?.player?.close()
                    card.track?.close()
                }
            }
            SdkEmbedCardLayout(card) {
                val video = card.video
                val provider = (video as? FfiCardVideo.Provider)?.player ?: card.track
                when {
                    provider != null ->
                        SdkProviderPreview(session, provider, card.picture, card.title)
                    video is FfiCardVideo.Clip ->
                        SdkMediaTile(
                            session,
                            SdkMessageMediaItem(
                                video.source,
                                FfiAttachmentKind.VIDEO,
                                card.title ?: uiLabel("Video"),
                                video.size,
                                video.mime,
                                card.picture?.source,
                            ),
                            onOpen,
                            onActions,
                        )
                    card.picture != null ->
                        SdkMediaTile(
                            session,
                            card.picture!!.mediaItem(card.title ?: ui(R.string.image_preview)),
                            onOpen,
                            onActions,
                        )
                }
            }
        }
    }
}

@Composable
internal fun SdkEmbedCardLayout(card: FfiLinkCardView, media: @Composable () -> Unit = {}) {
    val links = LocalUriHandler.current
    val accent = card.colour?.color()
    Column(
        Modifier.fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(accent ?: MaterialTheme.colorScheme.surfaceContainer)
            .padding(start = 3.dp)
            .background(MaterialTheme.colorScheme.surface)
            .then(if (accent != null) Modifier.background(accent.copy(alpha = .08f)) else Modifier)
    ) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            card.provider?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            card.author?.let { Text(it, style = MaterialTheme.typography.labelMedium) }
            card.title?.let { title ->
                Text(
                    title,
                    style = MaterialTheme.typography.titleSmall,
                    color = MaterialTheme.colorScheme.primary,
                    modifier =
                        if (card.page != null)
                            Modifier.clickable { links.openUri(card.page!!.address) }
                        else Modifier,
                )
            }
            card.description?.let { Text(it, style = MaterialTheme.typography.bodyMedium) }
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                card.fields.forEach { field ->
                    Column(Modifier.widthIn(min = 100.dp, max = 200.dp)) {
                        Text(field.label, style = MaterialTheme.typography.labelLarge)
                        Text(field.value, style = MaterialTheme.typography.bodyMedium)
                    }
                }
            }
        }
        media()
        card.footer?.let {
            Text(
                it,
                Modifier.padding(14.dp),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun SdkProviderPreview(
    session: FfiSession,
    player: FfiProviderPlayer,
    poster: FfiCardPicture?,
    title: String?,
) {
    val provider = remember(player) { player.snapshot() }
    val active = LocalSdkInlinePlayer.current ?: remember { mutableStateOf<Any?>(null) }
    val playing = active.value === player
    ReservedMedia(0, 0, fallback = provider.aspect, tag = "provider-preview") {
        if (playing) ProviderPlayer(player) { if (active.value === player) active.value = null }
        else {
            poster?.let {
                MediaImage(SdkMediaInput.Source(session, it.source), title ?: provider.name)
            }
            FilledTonalButton(
                onClick = { active.value = player },
                modifier = Modifier.align(Alignment.Center),
            ) {
                Icon(Icons.Outlined.PlayArrow, null)
                Text(ui(R.string.play_named, provider.name))
            }
        }
    }
}
