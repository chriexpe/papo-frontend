package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp

@Composable
internal fun NativeAccountFontSetting(
    server: NativeAppearanceDisplay,
    model: NativeAppearanceActions,
    busy: Boolean,
    previewSelection: AccountFontSize? = null,
    onPreviewChanged: (AccountFontSize) -> Unit = {},
) {
    val selected = previewSelection ?: server.selectedFont
    SettingsCard {
        Column(Modifier.then(settingTarget("text-size")).padding(16.dp)) {
            Text(ui(R.string.account_text_size), style = MaterialTheme.typography.titleMedium)
            Text(
                ui(R.string.account_text_size_description),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                AccountFontSize.entries.forEach { choice ->
                    FilterChip(
                        selected == choice,
                        {
                            onPreviewChanged(choice)
                            model.font(choice)
                        },
                        label = { Text(ui(choice.labelId)) },
                        enabled = !busy,
                        modifier = Modifier.testTag("account-font-${choice.value}"),
                    )
                }
            }
        }
    }
}

@Composable
internal fun NativeAccountDensitySetting(
    server: NativeAppearanceDisplay,
    model: NativeAppearanceActions,
    busy: Boolean,
    previewSelection: MessageDensity? = null,
    onPreviewChanged: (MessageDensity) -> Unit = {},
    previewStacked: Boolean? = null,
    onStackedChanged: (Boolean) -> Unit = {},
    previewGrouped: Boolean? = null,
    onGroupedChanged: (Boolean) -> Unit = {},
) {
    val appearance = server.appearance
    val selected = previewSelection ?: server.selectedDensity
    val stacked = previewStacked ?: appearance.stacked
    val grouped = previewGrouped ?: appearance.grouped
    SettingsCard {
        Column(Modifier.then(settingTarget("message-density")).padding(16.dp)) {
            Text(ui(R.string.message_density), style = MaterialTheme.typography.titleMedium)
            Text(
                ui(R.string.message_density_description),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                MessageDensity.entries.forEach { choice ->
                    FilterChip(
                        selected == choice,
                        {
                            onPreviewChanged(choice)
                            model.density(choice)
                        },
                        label = { Text(ui(choice.labelId)) },
                        enabled = !busy,
                        modifier = Modifier.testTag("message-density-${choice.value}"),
                    )
                }
            }
            // Grouping is independent of density and on by default for every preset.
            SettingsSwitch(
                ui(R.string.message_grouping),
                ui(R.string.message_grouping_description),
                grouped,
                "message-grouped",
            ) {
                onGroupedChanged(it)
                model.grouped(it)
            }
            // Stacking is relevant only to extra compact, but its value survives
            // switching density presets so it is restored when returning here.
            if (selected == MessageDensity.ExtraCompact)
                SettingsSwitch(
                    ui(R.string.extra_compact_stack),
                    ui(R.string.extra_compact_stack_description),
                    stacked,
                    "extra-compact-stack",
                ) {
                    onStackedChanged(it)
                    model.stacked(it)
                }
        }
    }
}

/**
 * Message text-size and density have independent editors and independent live samples. Highlight
 * colors remain in their existing editor unchanged.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun NativeAccountAppearanceEditor(
    server: NativeAppearanceDisplay,
    model: NativeAppearanceActions,
    busy: Boolean,
    density: Boolean,
    onDismiss: () -> Unit,
) {
    val prefs = LocalClientPreferences.current
    val current = server.appearance
    var previewFont by
        remember(server.url, server.me) { mutableStateOf<AccountFontSize?>(server.selectedFont) }
    var previewDensity by
        remember(server.url, server.me) { mutableStateOf<MessageDensity?>(server.selectedDensity) }
    var previewStacked by remember(server.url, server.me) { mutableStateOf(current.stacked) }
    var previewGrouped by remember(server.url, server.me) { mutableStateOf(current.grouped) }
    val sample =
        MessageAppearance(
            previewFont ?: current.font,
            previewDensity ?: current.density,
            previewStacked,
            previewGrouped,
        )
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheet,
    ) {
        Column(
            // Wrap to the required content height, up to 80% of the screen.
            // Only oversized content scrolls; Material 3 bottom-anchors the sheet.
            Modifier.fillMaxWidth()
                .heightIn(max = LocalConfiguration.current.screenHeightDp.dp * .80f)
                .navigationBarsPadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 12.dp)
                .testTag(if (density) "density-editor" else "font-editor"),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(
                ui(if (density) R.string.message_density else R.string.account_text_size),
                style = MaterialTheme.typography.titleLarge,
            )
            Text(
                ui(R.string.highlight_preview),
                style = MaterialTheme.typography.titleSmall,
            )
            SettingsCard {
                AccountMessagePreview(
                    sample,
                    showAvatars = prefs.avatars,
                    showTimestamps = prefs.timestamps,
                )
            }
            if (density)
                NativeAccountDensitySetting(
                    server,
                    model,
                    busy,
                    previewSelection = previewDensity,
                    onPreviewChanged = { previewDensity = it },
                    previewStacked = previewStacked,
                    onStackedChanged = { previewStacked = it },
                    previewGrouped = previewGrouped,
                    onGroupedChanged = { previewGrouped = it },
                )
            else
                NativeAccountFontSetting(
                    server,
                    model,
                    busy,
                    previewSelection = previewFont,
                    onPreviewChanged = { previewFont = it },
                )
            val status = server.status
            NativeAppearanceSyncStatus(server, model, status)
        }
    }
}

@Composable
internal fun NativeAppearanceSyncStatus(
    server: NativeAppearanceDisplay,
    model: NativeAppearanceActions,
    status: NativeAppearanceStatus,
) {
    if (status.busy) {
        Column(Modifier.padding(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            LinearProgressIndicator(Modifier.fillMaxWidth())
            Text(ui(R.string.appearance_syncing), style = MaterialTheme.typography.bodySmall)
        }
    } else
        status.error?.let { error ->
            Column(Modifier.padding(8.dp)) {
                Text(ui(error), color = MaterialTheme.colorScheme.error)
                TextButton(onClick = { model.retry() }) {
                    Text(ui(R.string.retry))
                }
            }
        }
}
