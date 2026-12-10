package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import dev.chrisbanes.haze.hazeSource

/**
 * Original native administration presentation; shared state and commands are supplied by the
 * caller.
 */
@Composable
internal fun NativeChannelAdministrationEditor(
    existing: NativeAdministrationChannelDisplay?,
    ui: NativeAdministrationPageDisplay,
    id: String?,
    category: Boolean,
    onDirty: (Boolean) -> Unit,
    onSaved: () -> Unit,
    onSave: (String, String, String, () -> Unit) -> Unit,
    onDelete: (() -> Unit) -> Unit,
    emojiPicker: @Composable (Boolean, (String) -> Unit, Modifier) -> Unit,
    open: (String, String) -> Unit,
) {
    if (id != null && existing == null) {
        if (!ui.loading && ui.error.isBlank())
            AdministrationEmpty(ui(R.string.this_channel_no_longer_exists))
        return
    }
    var nameField by
        rememberSaveable(id, stateSaver = TextFieldValue.Saver) {
            mutableStateOf(TextFieldValue(existing?.name.orEmpty()))
        }
    var topicField by
        rememberSaveable(id, stateSaver = TextFieldValue.Saver) {
            mutableStateOf(TextFieldValue(existing?.topic.orEmpty()))
        }
    val name = nameField.text
    val topic = topicField.text
    // Focus may move to sticker search without changing the insertion target.
    var insertionTarget by remember(id) { mutableStateOf("name") }
    var kind by
        rememberSaveable(id) {
            mutableStateOf(existing?.kind ?: if (category) "category" else "text")
        }
    var delete by remember { mutableStateOf(false) }
    val changed =
        if (id == null)
            name.isNotEmpty() ||
                topic.isNotEmpty() ||
                kind != (if (category) "category" else "text")
        else name != existing?.name || topic != existing.topic
    SideEffect { onDirty(changed) }
    val valid =
        administrationTextAccepts(FfiAdministrationText.CHANNEL_NAME, name) &&
            administrationTextAccepts(FfiAdministrationText.CHANNEL_TOPIC, topic)
    val target = LocalSettingTarget.current
    val list = rememberLazyListState()
    LaunchedEffect(target) {
        when (target) {
            "channel-topic" -> list.scrollToItem(2)
            "channel-delete" -> list.scrollToItem(if (kind == "category") 3 else 5)
        }
    }
    Box(Modifier.fillMaxSize()) {
        LazyColumn(
            Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-channel-editor"),
            state = list,
            contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            item {
                OutlinedTextField(
                    nameField,
                    { nameField = it },
                    Modifier.fillMaxWidth()
                        .then(settingTarget("channel-name"))
                        .onFocusChanged { if (it.isFocused) insertionTarget = "name" }
                        .testTag("admin-channel-name"),
                    label = {
                        Text(
                            if (kind == "category") ui(R.string.category_name)
                            else ui(R.string.channel_name)
                        )
                    },
                    singleLine = true,
                    enabled = !ui.busy && ui.canSubmit,
                    isError = !administrationTextAccepts(FfiAdministrationText.CHANNEL_NAME, name),
                    supportingText = { Text(ui(R.string.up_to_32_characters)) },
                )
            }
            item {
                SettingsLabel(ui(R.string.type))
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    (if (category || existing?.kind == "category") listOf("category" to "Category")
                        else listOf("text" to "Text", "voice" to "Voice"))
                        .forEach { (value, label) ->
                            FilterChip(
                                kind == value,
                                { kind = value },
                                label = { Text(uiLabel(label)) },
                                enabled = id == null && !ui.busy && ui.canSubmit && !category,
                            )
                        }
                }
                if (id != null)
                    Text(
                        ui(R.string.the_channel_type_is_fixed_after_creation),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
            }
            if (kind != "category") {
                item {
                    OutlinedTextField(
                        topicField,
                        { topicField = it },
                        Modifier.fillMaxWidth()
                            .then(settingTarget("channel-topic"))
                            .onFocusChanged { if (it.isFocused) insertionTarget = "topic" },
                        label = { Text(ui(R.string.description)) },
                        minLines = 3,
                        maxLines = 8,
                        enabled = !ui.busy && ui.canSubmit,
                        isError =
                            !administrationTextAccepts(FfiAdministrationText.CHANNEL_TOPIC, topic),
                        supportingText = { Text("${topic.codePointCount(0,topic.length)} / 512") },
                    )
                }
                if (id != null)
                    item {
                        SettingsCard {
                            SettingsLink(
                                ui(R.string.channel_access),
                                ui(R.string.read_send_moderate_and_connect_by_role),
                                Icons.Outlined.Lock,
                                { open("Access/$id", "channel-access") },
                                target = "channel-access",
                            )
                        }
                    }
            }
            item {
                Button(
                    enabled = valid && !ui.busy && ui.canSubmit && (id == null || changed),
                    onClick = {
                        onSave(name, kind, topic, onSaved)
                    },
                    modifier =
                        Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag("save-channel"),
                ) {
                    Text(
                        if (id == null)
                            ui(
                                if (kind == "category") R.string.create_category
                                else R.string.create_channel
                            )
                        else ui(R.string.save_channel)
                    )
                }
            }
            if (id != null)
                item {
                    OutlinedButton(
                        enabled = !ui.busy && ui.canSubmit,
                        onClick = { delete = true },
                        modifier =
                            Modifier.fillMaxWidth()
                                .heightIn(min = 48.dp)
                                .then(settingTarget("channel-delete")),
                    ) {
                        Icon(Icons.Outlined.DeleteOutline, null)
                        Spacer(Modifier.width(8.dp))
                        Text(
                            ui(
                                if (kind == "category") R.string.delete_category
                                else R.string.delete_channel
                            ),
                            color = MaterialTheme.colorScheme.error,
                        )
                    }
                }
        }
        emojiPicker(
            !ui.busy && ui.canSubmit,
            { choice ->
                if (insertionTarget == "topic" && kind != "category") {
                    topicField = insertSdkAdministrationText(topicField, choice)
                } else {
                    nameField = insertSdkAdministrationText(nameField, choice)
                }
            },
            Modifier.fillMaxSize(),
        )
    }
    if (delete && id != null)
        AdministrationDelete(
            ui(R.string.delete_named, name.ifBlank { ui(R.string.channel) }),
            if (kind == "category")
                ui(R.string.this_removes_the_category_other_channels_remain_available)
            else ui(R.string.this_permanently_deletes_the_channel_and_its_messages),
            ui.busy,
            { delete = false },
            error = ui.error.takeIf(String::isNotBlank),
            confirmEnabled = ui.canSubmit,
        ) {
            onDelete {
                delete = false
                onSaved()
            }
        }
}
