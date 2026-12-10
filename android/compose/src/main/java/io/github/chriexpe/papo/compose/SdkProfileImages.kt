package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiMediaSource
import com.papo.sdk.generated.FfiSession
import kotlinx.coroutines.CancellationException

/** Reuses the native decoded-image loader; source access and invalidation belong to the SDK. */
@Composable
internal fun SdkUserAvatar(
    session: FfiSession,
    id: String,
    name: String,
    modifier: Modifier = Modifier,
    shape: Shape = CircleShape,
) {
    val input =
        remember(session, id) { SdkMediaInput.Source(session, FfiMediaSource.UserAvatar(id)) }
    val image by
        produceState<Any?>(null, input) {
            try {
                sdkImageDeliveries(input).collect { value = it }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                value = null
            }
        }
    var loaded by remember(input, image) { mutableStateOf(false) }
    val context = LocalContext.current
    Box(
        modifier.size(40.dp).clip(shape).testTag("avatar-$id").semantics {
            contentDescription = ui(R.string.member_avatar, name)
        }
    ) {
        if (!loaded) Avatar(name, Modifier.fillMaxSize(), shape)
        image?.let {
            ManagedAsyncImage(
                it,
                null,
                MediaImages.loader(context),
                Modifier.fillMaxSize(),
                ContentScale.Crop,
                onSuccess = { loaded = true },
                onError = { loaded = false },
                retentionKey = (it as? CachedImage)?.identity.orEmpty(),
                eager = true,
            )
        }
    }
}
