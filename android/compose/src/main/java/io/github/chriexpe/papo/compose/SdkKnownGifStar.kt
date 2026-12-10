package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.StarBorder
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** A known SDK expression identity can be starred without inferring ownership from its URL. */
@Composable
internal fun SdkKnownGifStar(
    owner: SdkSessionOwner,
    gif: FfiGif?,
    owned: FfiOwnedGif?,
    onFailure: (Int) -> Unit,
    modifier: Modifier = Modifier,
    light: Boolean = false,
) {
    val expressions by (LocalSdkExpressions.current ?: rememberSdkExpressions(owner))
    val id =
        owned?.let { FfiExpressionId.OwnedGif(it.id) }
            ?: gif?.let { FfiExpressionId.Gif(it.id) }
            ?: return
    val available = expressions.library != null && expressions.fault == null && !expressions.closed
    val selected = expressions.library?.favorites?.any { it.id == id } == true
    var busy by remember(owner, id) { mutableStateOf(false) }
    val scope = rememberSdkSurfaceScope(owner)
    IconButton(
        enabled = available && !busy && !owner.isRetiring,
        onClick = {
            busy = true
            scope.launch {
                try {
                    if (owned != null) owner.session.favoriteOwnedGif(owned.id, !selected)
                    else if (gif != null) owner.session.favoriteGif(gif, !selected)
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    onFailure(R.string.couldn_t_update_this_favorite_try_again)
                } finally {
                    busy = false
                }
            }
        },
        modifier =
            modifier.padding(4.dp).size(48.dp).semantics {
                stateDescription =
                    when {
                        !available -> ui(R.string.sdk_expression_unavailable)
                        selected -> ui(R.string.favorite)
                        else -> ui(R.string.not_favorite)
                    }
            },
    ) {
        Icon(
            if (selected) Icons.Outlined.Star else Icons.Outlined.StarBorder,
            if (selected) ui(R.string.remove_gif_from_favorites) else ui(R.string.favorite_gif),
            tint =
                if (selected) MaterialTheme.colorScheme.primary
                else if (light) Color.White else MaterialTheme.colorScheme.onSurface,
        )
    }
}
