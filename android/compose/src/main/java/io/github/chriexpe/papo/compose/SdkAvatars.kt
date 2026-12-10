package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import coil3.request.ImageRequest
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException

/** Original avatar geometry and initials; the captured SDK source supplies image freshness. */
@Composable
internal fun SdkUserAvatar(
    owner: SdkSessionOwner,
    id: String,
    name: String,
    modifier: Modifier = Modifier,
    shape: Shape = CircleShape,
) = SdkAvatar(owner, FfiAvatarOwner.User(id), name, modifier, shape)

@Composable
internal fun SdkAvatar(
    owner: SdkSessionOwner,
    avatarOwner: FfiAvatarOwner?,
    name: String,
    modifier: Modifier = Modifier,
    shape: Shape = CircleShape,
) {
    val source =
        when (avatarOwner) {
            is FfiAvatarOwner.User -> FfiMediaSource.UserAvatar(avatarOwner.userId)
            is FfiAvatarOwner.Webhook -> FfiMediaSource.WebhookAvatar(avatarOwner.webhookId)
            else -> null
        }
    val context = LocalContext.current
    val image by
        key(owner, source) {
            produceState<Any?>(null) {
                if (source != null)
                    try {
                        sdkImageDeliveries(SdkMediaInput.Source(owner, source)).collect {
                            value = it
                        }
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        value = null
                    }
            }
        }
    var loaded by remember(owner, source, image) { mutableStateOf(false) }
    val id =
        when (avatarOwner) {
            is FfiAvatarOwner.User -> avatarOwner.userId
            is FfiAvatarOwner.Webhook -> avatarOwner.webhookId
            else -> "unavailable"
        }
    Box(
        modifier.size(40.dp).clip(shape).testTag("avatar-$id").semantics {
            contentDescription = ui(R.string.member_avatar, name)
            stateDescription = if (loaded) ui(R.string.avatar_loaded) else uiLabel("Initials")
        },
        contentAlignment = Alignment.Center,
    ) {
        if (!loaded) Avatar(name, Modifier.fillMaxSize(), shape)
        if (image != null)
            ManagedAsyncImage(
                ImageRequest.Builder(context).data(image).size(256).build(),
                null,
                MediaImages.loader(context),
                modifier = Modifier.fillMaxSize(),
                contentScale = ContentScale.Crop,
                onSuccess = { loaded = true },
                onError = { loaded = false },
                retentionKey = "sdk-avatar/$owner/$source/$image",
                eager = true,
            )
    }
}

/** Existing banner backdrop and Crop fit, without profile fetching from the image leaf. */
@Composable
internal fun SdkProfileBanner(
    owner: SdkSessionOwner,
    source: FfiMediaSource?,
    modifier: Modifier,
) {
    val context = LocalContext.current
    val image =
        remember(owner, source) { source?.let { sdkMediaImage(SdkMediaInput.Source(owner, it)) } }
    Box(modifier.background(MaterialTheme.colorScheme.primary.copy(alpha = .16f))) {
        image?.let {
            ManagedAsyncImage(
                it,
                ui(R.string.profile_banner),
                MediaImages.loader(context),
                Modifier.fillMaxSize(),
                ContentScale.Crop,
            )
        }
    }
}
