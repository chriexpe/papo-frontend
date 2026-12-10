package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import com.papo.sdk.ChannelState
import com.papo.sdk.channelDeliveries
import com.papo.sdk.generated.*

/** The existing Android SDK list owns ordered application of the shared channel diffs. */
@Stable
internal class SdkAdministrationChannels {
    val state = ChannelState()
    var ready by mutableStateOf(false)
    var failure by mutableStateOf<Exception?>(null)
    val nativeItems: List<NativeAdministrationChannelDisplay> =
        object : AbstractList<NativeAdministrationChannelDisplay>() {
            override val size: Int
                get() = state.rows.items.size

            override fun get(index: Int) = state.rows.items[index].administrationDisplay()
        }
    val items: List<FfiChannelItem>
        get() = state.rows.items
}

@Composable
internal fun rememberSdkAdministrationChannels(owner: SdkSessionOwner): SdkAdministrationChannels {
    val rows = remember(owner) { SdkAdministrationChannels() }
    val source = remember(owner) { owner.session.channelDeliveries() }
    SdkSessionObservation(
        owner,
        source,
        onFailure = {
            rows.ready = false
            rows.failure = it
        },
    ) {
        rows.state.apply(it)
        rows.ready = true
        rows.failure = null
    }
    DisposableEffect(rows) { onDispose { rows.state.close() } }
    return rows
}

internal fun FfiChannelItem.administrationDisplay() =
    NativeAdministrationChannelDisplay(
        id,
        name.orEmpty(),
        kind.name.lowercase(),
        topic.orEmpty(),
        position,
        parentId,
    )
