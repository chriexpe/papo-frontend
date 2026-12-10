package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import com.papo.sdk.generated.*

/** Original server-header controls and panel return path over admitted SDK display facts. */
@Composable
internal fun SdkServerHeader(
    owner: SdkSessionOwner,
    server: FfiSavedServer,
    metadata: FfiAdmittedServer?,
    canAdmin: Boolean,
    slots: SdkChannelListSlots,
    modifier: Modifier = Modifier,
) {
    var panel by rememberSaveable(server.id) { mutableStateOf("") }
    var settingsFromInfo by remember { mutableStateOf(false) }
    val dimensions = LocalUiDimensions.current
    val name = metadata?.name ?: server.address
    NativeServerHeader(
        name,
        canAdmin,
        onInfo = { panel = "info" },
        onSettings = {
            settingsFromInfo = false
            panel = "settings"
        },
        icon = {
            slots.serverImage(owner.session, metadata, name, Modifier.size(dimensions.headerIcon))
        },
        modifier = modifier,
    )
    if (panel == "info")
        slots.serverInfo(
            owner,
            server,
            metadata,
            canAdmin,
            {
                settingsFromInfo = true
                panel = "settings"
            },
            { panel = "" },
        )
    if (panel == "settings" && canAdmin)
        slots.serverSettings(owner, server) { panel = if (settingsFromInfo) "info" else "" }
    LaunchedEffect(canAdmin) { if (!canAdmin && panel == "settings") panel = "" }
}

/** Native server header fields and controls, also used by the explicitly local sample. */
@Composable
internal fun NativeServerHeader(
    name: String,
    showSettings: Boolean,
    onInfo: () -> Unit,
    onSettings: () -> Unit,
    icon: @Composable () -> Unit,
    modifier: Modifier = Modifier,
) {
    val dimensions = LocalUiDimensions.current
    GlassPill(modifier.fillMaxWidth(), radius = 24) {
        Row(
            Modifier.fillMaxWidth()
                .height(dimensions.headerHeight)
                .testTag("server-header")
                .clickable(onClickLabel = ui(R.string.server_information), onClick = onInfo)
                .padding(horizontal = dimensions.surfaceInset),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(dimensions.touchSize), contentAlignment = Alignment.Center) {
                UpdateIndicator(fallback = icon)
            }
            Text(
                name,
                Modifier.weight(1f).testTag("server-header-name"),
                style = MaterialTheme.typography.titleMedium,
                textAlign = TextAlign.Center,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (showSettings)
                IconButton(onClick = onSettings) {
                    Icon(Icons.Outlined.Settings, ui(R.string.server_settings))
                }
            else Spacer(Modifier.size(dimensions.touchSize))
        }
    }
}
