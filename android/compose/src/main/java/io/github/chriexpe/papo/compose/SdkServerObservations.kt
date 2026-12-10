package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import com.papo.sdk.generated.FfiServerMetadata
import com.papo.sdk.sdkObservation

/** One mounted native consumer of the original SDK server projection. */
@Composable
internal fun rememberSdkServerMetadata(
    owner: SdkSessionOwner,
    onFailure: (Exception) -> Unit = {},
): FfiServerMetadata? {
    var metadata by remember(owner) { mutableStateOf<FfiServerMetadata?>(null) }
    val source =
        remember(owner) {
            sdkObservation(
                open = { owner.session.observeServerMetadata() },
                initial = { it.snapshot() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        }
    SdkSessionObservation(
        owner,
        source,
        onFailure = {
            metadata = null
            onFailure(it)
        },
    ) {
        metadata = it
    }
    return metadata
}
