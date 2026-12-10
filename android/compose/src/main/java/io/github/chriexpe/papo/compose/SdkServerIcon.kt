package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiAdmittedServer
import com.papo.sdk.generated.FfiMediaSource
import kotlinx.coroutines.CancellationException

/** Original server-icon presentation; only an admitted account supplies its SDK image selector. */
@Composable
internal fun SdkServerIcon(
    owner: SdkSessionOwner?,
    metadata: FfiAdmittedServer?,
    name: String,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val input =
        remember(owner, metadata?.iconFormat) {
            if (owner == null || metadata?.iconFormat.isNullOrBlank()) null
            else SdkMediaInput.Source(owner, FfiMediaSource.ServerIcon)
        }
    val image by
        key(owner, input) {
            produceState<Any?>(null, input) {
                if (input != null) {
                    try {
                        sdkImageDeliveries(input).collect { value = it }
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        value = null
                    }
                }
            }
        }
    var loaded by remember(input, image) { mutableStateOf(false) }
    Box(
        modifier.size(48.dp).clip(RoundedCornerShape(16.dp)).testTag("server-icon").semantics {
            contentDescription = ui(R.string.label_1_s_server_icon, name)
            stateDescription = if (loaded) ui(R.string.icon_loaded) else uiLabel("Initials")
        }
    ) {
        if (!loaded) Avatar(name, Modifier.fillMaxSize())
        image?.let {
            ManagedAsyncImage(
                it,
                null,
                MediaImages.loader(context),
                Modifier.fillMaxSize(),
                ContentScale.Crop,
                onSuccess = { loaded = true },
                onError = { loaded = false },
                retentionKey = "sdk-server/$input/$image",
                eager = true,
            )
        }
    }
}
