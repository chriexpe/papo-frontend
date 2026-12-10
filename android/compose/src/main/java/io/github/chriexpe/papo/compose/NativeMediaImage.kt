@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.BrokenImage
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import coil3.request.ImageRequest
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.Flow

/**
 * Existing native loading, error/retry and fitted-picture presentation; sources own their bytes.
 */
@Composable
internal fun BoxScope.NativeMediaImage(
    sourceKey: Any,
    description: String,
    load: () -> Flow<Any>,
    onClick: (() -> Unit)? = null,
    onActions: (() -> Unit)? = null,
    onRatio: (Float) -> Unit = {},
) {
    val context = LocalContext.current
    var retry by remember(sourceKey) { mutableIntStateOf(0) }
    var decodeError by remember(sourceKey, retry) { mutableStateOf(false) }
    var decoded by remember(sourceKey, retry) { mutableStateOf(false) }
    var imageRatio by remember(sourceKey) { mutableStateOf<Float?>(null) }
    val data by
        produceState<Any?>(null, sourceKey, retry) {
            value = null
            try {
                load().collect { value = it }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                decodeError = true
            }
        }
    val loader = remember(context) { MediaImages.loader(context) }
    val request = remember(data) { ImageRequest.Builder(context).data(data).build() }
    if (data != null && !decodeError) {
        FittedMediaContent(imageRatio) {
            ManagedAsyncImage(
                request,
                description,
                imageLoader = loader,
                modifier =
                    Modifier.fillMaxSize()
                        .semantics {
                            stateDescription =
                                if (decoded) ui(R.string.loaded) else ui(R.string.loading)
                        }
                        .then(
                            if (onClick != null)
                                Modifier.combinedClickable(
                                    onClick = onClick,
                                    onLongClick = onActions,
                                    onLongClickLabel = ui(R.string.message_actions),
                                )
                            else Modifier
                        ),
                contentScale = ContentScale.Fit,
                onSuccess = {
                    decoded = true
                    val image = it.result.image
                    if (image.width > 0 && image.height > 0) {
                        val ratio = image.width.toFloat() / image.height
                        imageRatio = ratio
                        onRatio(ratio)
                    }
                },
                onError = { decodeError = true },
                retentionKey = "image/$sourceKey",
            )
        }
    } else if (!decodeError)
        CircularProgressIndicator(Modifier.align(Alignment.Center).size(24.dp), strokeWidth = 2.dp)
    if (decodeError)
        Column(
            Modifier.align(Alignment.Center).padding(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Icon(Icons.Outlined.BrokenImage, null)
            Text(ui(R.string.image_unavailable), style = MaterialTheme.typography.bodySmall)
            TextButton(onClick = { retry++ }) { Text(ui(R.string.retry)) }
        }
}
