package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*

/** Only the explicit Preview tab requests SDK media; changing a URL field never starts a read. */
@Composable
internal fun SdkEmbedAuthoringPreview(
    session: FfiSession,
    draft: FfiEmbedInput,
    files: List<FfiOutgoingAttachment>,
) {
    val color =
        remember(draft.color) {
            try {
                draft.color?.let { Color(android.graphics.Color.parseColor(it)) }
            } catch (_: IllegalArgumentException) {
                null
            }
        }
    Column(
        Modifier.fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(color ?: MaterialTheme.colorScheme.surfaceContainer)
            .padding(start = 3.dp)
            .background(MaterialTheme.colorScheme.surface)
    ) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            draft.siteName?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                draft.author?.iconUrl?.let {
                    Box(Modifier.size(24.dp)) {
                        MediaImage(
                            SdkMediaInput.Source(session, FfiMediaSource.External(it)),
                            ui(R.string.embed_author_icon),
                        )
                    }
                }
                draft.author?.name?.let { Text(it, style = MaterialTheme.typography.labelMedium) }
            }
            draft.title?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.titleSmall,
                    color = MaterialTheme.colorScheme.primary,
                )
            }
            draft.description?.let { Text(it, style = MaterialTheme.typography.bodyMedium) }
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                draft.fields.orEmpty().forEach { field ->
                    Column(
                        if (field.inline == true) Modifier.widthIn(min = 100.dp, max = 200.dp)
                        else Modifier.fillMaxWidth()
                    ) {
                        Text(field.name, style = MaterialTheme.typography.labelLarge)
                        Text(field.value, style = MaterialTheme.typography.bodyMedium)
                    }
                }
            }
        }
        val picture = draft.thumbnail ?: draft.image
        val video = draft.video?.url
        if (video != null) {
            var playing by remember(video) { mutableStateOf(false) }
            ReservedMedia(0, 0) {
                val poster =
                    picture?.url?.let { SdkMediaInput.Source(session, FfiMediaSource.External(it)) }
                PlayableMedia(
                    SdkMediaInput.Source(session, FfiMediaSource.External(video)),
                    "embed-authoring-video",
                    draft.title ?: ui(R.string.embed_video),
                    playing,
                    { playing = true },
                    poster = poster,
                )
            }
        } else if (picture != null)
            ReservedMedia(0, 0, fallback = 4f / 3f) {
                SdkAuthoredImage(session, picture, files, draft.title.orEmpty())
            }
        draft.footer?.text?.let {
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
private fun BoxScope.SdkAuthoredImage(
    session: FfiSession,
    media: FfiEmbedMediaInput,
    files: List<FfiOutgoingAttachment>,
    title: String,
) {
    if (media.attachmentName != null) {
        val attachment = files.singleOrNull { it.filename == media.attachmentName }
        val staged = attachment?.let { rememberAttachmentPreview(it.payload) }
        if (staged != null) MediaImage(SdkMediaInput.Staged(session, staged), title)
        else Text(ui(R.string.image_unavailable))
    } else
        media.url?.let {
            MediaImage(SdkMediaInput.Source(session, FfiMediaSource.External(it)), title)
        }
}
