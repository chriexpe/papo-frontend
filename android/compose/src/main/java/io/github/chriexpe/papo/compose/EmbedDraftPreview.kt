package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.Movie
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiEmbedInput
import com.papo.sdk.generated.FfiEmbedMediaInput
import com.papo.sdk.generated.authoredEmbedCard

/**
 * A card as it will look once sent, drawn by the same card the timeline uses from the SDK's
 * authored card. Its media are placeholders naming the link or file: nothing typed is fetched from
 * the phone before the server relays it (Christian, 2026-12-11).
 */
@Composable
internal fun EmbedAuthoringPreview(draft: FfiEmbedInput) {
    val card = remember(draft) { authoredEmbedCard(draft)?.snapshot() }
    val media: @Composable () -> Unit = {
        val video = draft.video
        val picture = draft.image ?: draft.thumbnail
        if (video != null) MediaPlaceholder(Icons.Outlined.Movie, video)
        else if (picture != null) MediaPlaceholder(Icons.Outlined.Image, picture)
    }
    if (card != null) LinkCardLayout(card) { media() }
    else Column(verticalArrangement = Arrangement.spacedBy(8.dp)) { media() }
}

/** A media box saying what will be shown there: the link, or the file's name. */
@Composable
private fun MediaPlaceholder(icon: ImageVector, media: FfiEmbedMediaInput) {
    Row(
        Modifier.fillMaxWidth()
            .heightIn(min = 96.dp)
            .clip(RoundedCornerShape(12.dp))
            .background(MaterialTheme.colorScheme.surfaceContainerHigh)
            .padding(16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(icon, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(
            media.attachmentName ?: media.url.orEmpty(),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
