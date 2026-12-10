package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import com.papo.sdk.generated.*

/** Required native feature composition; no default placeholder or no-op destination. */
internal class SdkChannelListSlots(
    val search:
        @Composable
        (
            SdkSessionOwner,
            SdkChannelLists,
            Boolean,
            (SdkConversationTarget, FfiTimelineOpen?) -> Unit,
            Modifier,
            @Composable () -> Unit,
        ) -> Unit,
    val serverInfo:
        @Composable
        (
            SdkSessionOwner,
            FfiSavedServer,
            FfiAdmittedServer?,
            Boolean,
            () -> Unit,
            () -> Unit,
        ) -> Unit,
    val serverSettings: @Composable (SdkSessionOwner, () -> Unit) -> Unit,
    val serverImage: @Composable (FfiSession?, FfiAdmittedServer?, String, Modifier) -> Unit,
    val avatar: @Composable (SdkSessionOwner, String, String, Modifier, Shape) -> Unit,
    val nameColor: @Composable (SdkSessionOwner, String) -> Color,
)
