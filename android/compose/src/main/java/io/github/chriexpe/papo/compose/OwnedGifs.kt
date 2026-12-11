package io.github.chriexpe.papo.compose

import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.StarBorder
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiExpressionItem
import com.papo.sdk.generated.FfiGif
import com.papo.sdk.generated.FfiMediaSource
import com.papo.sdk.generated.FfiOwnedGif
import com.papo.sdk.generated.FfiOwnedGifCandidate
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** A GIF the picker offers: the provider's, or this account's own copy of one saved from chat. */
internal sealed interface PickedGif {
    /** Unique in one list. */
    val key: String

    data class Provider(val gif: FfiGif) : PickedGif {
        override val key = "provider/${gif.id}"
    }

    data class Owned(val gif: FfiOwnedGif) : PickedGif {
        override val key = "owned/${gif.id}"
    }
}

/** A library item's GIF, if it is one. */
internal fun pickedGif(item: FfiExpressionItem): PickedGif? =
    item.gif?.let(PickedGif::Provider) ?: item.ownedGif?.let(PickedGif::Owned)

/**
 * One owned GIF in the picker's grid: its copy through the SDK, a press picks it, the star takes it
 * out of Favorites (`favoriteOwnedGif`).
 */
@Composable
internal fun OwnedGifTile(scope: AccountScope, gif: FfiOwnedGif, onPick: () -> Unit) {
    val coroutines = rememberCoroutineScope()
    Box(
        Modifier.fillMaxWidth()
            .height(132.dp)
            .clip(RoundedCornerShape(16.dp))
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .clickable(onClickLabel = gif.title.ifBlank { ui(R.string.gifs) }, onClick = onPick)
    ) {
        MediaImage(
            scope.media(FfiMediaSource.OwnedGif(gif.id)),
            gif.title.ifBlank { "GIF" },
            viewer = false,
            gif = true,
        )
        IconButton(
            onClick = {
                coroutines.launch {
                    runCatching { scope.session.favoriteOwnedGif(gif.id, false) }
                }
            },
            modifier = Modifier.align(Alignment.TopEnd),
        ) {
            Icon(
                Icons.Outlined.Star,
                ui(R.string.remove_gif_from_favorites),
                tint = MaterialTheme.colorScheme.primary,
            )
        }
    }
}

/**
 * The star on a GIF in a message (as before: top right, light on the picture). A provider's GIF
 * ([provider]) toggles in Favorites; any other ([candidate], from the SDK's `ownedGifCandidates`)
 * is copied into this account's own GIFs, which keeps it when the message goes, and its star is
 * filled while the SDK says that copy is a favorite (`savedOwnedGif`); pressing it then takes it
 * out of Favorites.
 */
@Composable
internal fun BoxScope.GifStar(
    scope: AccountScope,
    provider: FfiGif?,
    candidate: FfiOwnedGifCandidate?,
) {
    if (provider == null && candidate == null) return
    val context = LocalContext.current
    val coroutines = rememberCoroutineScope()
    val favorites = scope.favoriteGifs
    val saved by
        produceState<FfiOwnedGif?>(null, candidate, favorites) {
            value =
                try {
                    candidate?.let { scope.session.savedOwnedGif(it.source) }
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (_: Exception) {
                    null
                }
        }
    val favorite =
        if (provider != null) favorites.any { (it as? PickedGif.Provider)?.gif?.id == provider.id }
        else saved != null
    IconButton(
        onClick = {
            coroutines.launch {
                try {
                    val owned = saved
                    if (provider != null) scope.session.favoriteGif(provider, !favorite)
                    else if (owned != null) scope.session.favoriteOwnedGif(owned.id, false)
                    else if (candidate != null)
                        scope.session.acquireOwnedGif(candidate.source, candidate.title)
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (_: Exception) {
                    Toast.makeText(context, ui(R.string.couldn_t_save_this_gif), Toast.LENGTH_SHORT)
                        .show()
                }
            }
        },
        modifier =
            Modifier.align(Alignment.TopEnd).padding(4.dp).size(48.dp).semantics {
                stateDescription = if (favorite) uiLabel("Favorite") else ui(R.string.not_favorite)
            },
    ) {
        Icon(
            if (favorite) Icons.Outlined.Star else Icons.Outlined.StarBorder,
            if (favorite) ui(R.string.remove_gif_from_favorites) else ui(R.string.favorite_gif),
            tint = if (favorite) MaterialTheme.colorScheme.primary else Color.White,
        )
    }
}
