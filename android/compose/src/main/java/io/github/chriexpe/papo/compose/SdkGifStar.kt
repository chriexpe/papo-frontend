package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.StarBorder
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiOwnedGif
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** An unowned source is acquired explicitly; only returned shared identity can prove membership. */
@Composable
internal fun SdkGifStar(
    owner: SdkSessionOwner,
    item: SdkMessageMediaItem,
    modifier: Modifier = Modifier,
) {
    var acquired by remember(owner, item.source) { mutableStateOf<FfiOwnedGif?>(null) }
    var failure by remember(owner, item.source) { mutableStateOf<Int?>(null) }
    val report = LocalSdkMediaFailure.current ?: { message: Int -> failure = message }
    val scope = rememberSdkSurfaceScope(owner)
    var busy by remember(owner, item.source) { mutableStateOf(false) }
    if (item.gif != null || acquired != null)
        SdkKnownGifStar(owner, item.gif, acquired, report, modifier)
    else
        item.ownedGif?.let { candidate ->
            IconButton(
                enabled = !busy,
                onClick = {
                    busy = true
                    scope.launch {
                        try {
                            acquired =
                                owner.session.acquireOwnedGif(candidate.source, candidate.title)
                        } catch (cancelled: CancellationException) {
                            throw cancelled
                        } catch (_: Exception) {
                            report(R.string.gif_unavailable)
                        } finally {
                            busy = false
                        }
                    }
                },
                modifier =
                    modifier.padding(4.dp).size(48.dp).semantics {
                        // The SDK has no source-to-owned-id query; this action makes no false
                        // membership claim.
                        stateDescription = ui(R.string.favorite_gif)
                    },
            ) {
                if (busy) CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                else
                    Icon(
                        Icons.Outlined.StarBorder,
                        ui(R.string.favorite_gif),
                        tint = MaterialTheme.colorScheme.onSurface,
                    )
            }
        }
    if (failure != null)
        AlertDialog(
            onDismissRequest = { failure = null },
            title = { Text(ui(failure ?: R.string.gif_unavailable)) },
            confirmButton = {
                TextButton(onClick = { failure = null }) { Text(ui(R.string.close)) }
            },
        )
}
