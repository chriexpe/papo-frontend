@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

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
import androidx.lifecycle.viewModelScope
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

internal class SdkAppearanceFields(session: FfiSession) : SdkOperationForm(session) {
    var config by mutableStateOf<FfiUserConfig?>(null)
        private set

    var reading by mutableStateOf(false)
        private set

    var readFailure by mutableStateOf<Exception?>(null)
        private set

    var font by mutableStateOf<AccountFontSize?>(null)
    var density by mutableStateOf<MessageDensity?>(null)

    fun load() {
        if (reading) return
        reading = true
        readFailure = null
        viewModelScope.launch {
            try {
                session.operations().use { operations ->
                    val result = operations.accountConfig()
                    result.context.use { context ->
                        context.validate()
                        config = (result.value as? FfiOperationValue.AccountConfig)?.value
                    }
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                readFailure = failure
            } finally {
                reading = false
            }
        }
    }

    fun change(change: FfiDisplayChange) {
        if (busy || unknown) return
        edited()
        submit(
            acknowledged = {
                font = null
                density = null
            },
            accept = {
                config = (it as? FfiOperationValue.UserSettings)?.value?.config
                false
            },
        ) {
            it.changeDisplay(change)
        }
    }
}

@Composable
internal fun SdkAccountAppearance(session: FfiSession, density: Boolean, onDismiss: () -> Unit) {
    val form = rememberSdkForm(session, "account-appearance") { SdkAppearanceFields(session) }
    val preferences = LocalClientPreferences.current
    val account = session.account()
    val display = form.config?.display
    val current = preferences.messageAppearance(account, display)
    val sample =
        current.copy(font = form.font ?: current.font, density = form.density ?: current.density)
    LaunchedEffect(form) { form.load() }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    ) {
        Column(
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
            Text(ui(R.string.highlight_preview), style = MaterialTheme.typography.titleSmall)
            SettingsCard {
                AccountMessagePreview(
                    sample,
                    display?.showAvatars ?: true,
                    display?.showTimestamps ?: true,
                )
            }
            if (form.reading) LinearProgressIndicator(Modifier.fillMaxWidth())
            form.readFailure?.let { SettingsError(operationFailureMessage(it), form::load) }
            val enabled = display != null && !form.busy && !form.unknown && !form.reading
            SettingsCard {
                Column(Modifier.padding(16.dp)) {
                    if (density) {
                        Text(
                            ui(R.string.message_density_description),
                            style = MaterialTheme.typography.bodySmall,
                        )
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            MessageDensity.entries.forEach { choice ->
                                FilterChip(
                                    sample.density == choice,
                                    onClick = {
                                        preferences.setExtraCompact(
                                            account,
                                            choice == MessageDensity.ExtraCompact,
                                        )
                                        if (choice != MessageDensity.ExtraCompact) {
                                            form.density = choice
                                            form.change(
                                                FfiDisplayChange.MessageDensity(choice.value)
                                            )
                                        }
                                    },
                                    enabled = enabled,
                                    label = { Text(ui(choice.labelId)) },
                                    modifier = Modifier.testTag("message-density-${choice.value}"),
                                )
                            }
                        }
                        SettingsSwitch(
                            ui(R.string.message_grouping),
                            ui(R.string.message_grouping_description),
                            current.grouped,
                            "message-grouped",
                            onChange = { preferences.setMessageGrouping(account, it) },
                        )
                        if (sample.density == MessageDensity.ExtraCompact)
                            SettingsSwitch(
                                ui(R.string.extra_compact_stack),
                                ui(R.string.extra_compact_stack_description),
                                current.stacked,
                                "extra-compact-stack",
                                onChange = { preferences.setExtraCompactStacked(account, it) },
                            )
                    } else {
                        Text(
                            ui(R.string.account_text_size_description),
                            style = MaterialTheme.typography.bodySmall,
                        )
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            AccountFontSize.entries.forEach { choice ->
                                FilterChip(
                                    sample.font == choice,
                                    onClick = {
                                        form.font = choice
                                        form.change(FfiDisplayChange.FontSize(choice.value))
                                    },
                                    enabled = enabled,
                                    label = { Text(ui(choice.labelId)) },
                                    modifier = Modifier.testTag("account-font-${choice.value}"),
                                )
                            }
                        }
                    }
                }
            }
            SdkOperationStatus(form, FfiMetadataScope.AccountSettings)
            OutlinedButton(enabled = !form.reading, onClick = form::load) {
                Text(ui(R.string.sdk_operation_refresh))
            }
        }
    }
}

/** The caller supplies SDK-confirmed values; absent evidence never becomes a false setting. */
@Composable
internal fun SdkAccountDisplaySwitches(session: FfiSession) {
    val form = rememberSdkForm(session, "account-display-switches") { SdkAppearanceFields(session) }
    val display = form.config?.display
    LaunchedEffect(form) { form.load() }
    Column {
        display?.showAvatars?.let { value ->
            ListItem(
                headlineContent = { Text(ui(R.string.show_avatars)) },
                trailingContent = {
                    Switch(
                        value,
                        enabled = !form.busy && !form.unknown,
                        onCheckedChange = { form.change(FfiDisplayChange.ShowAvatars(it)) },
                    )
                },
            )
        }
        display?.showTimestamps?.let { value ->
            ListItem(
                headlineContent = { Text(ui(R.string.show_timestamps)) },
                trailingContent = {
                    Switch(
                        value,
                        enabled = !form.busy && !form.unknown,
                        onCheckedChange = { form.change(FfiDisplayChange.ShowTimestamps(it)) },
                    )
                },
            )
        }
        SdkOperationStatus(form, FfiMetadataScope.AccountSettings)
        form.readFailure?.let { SettingsError(operationFailureMessage(it), form::load) }
    }
}
